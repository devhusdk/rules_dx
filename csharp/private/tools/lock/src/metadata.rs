use alloc::collections::BTreeSet;

const CLI_HEADER: usize = 14;
const MODULE: usize = 0x00;
const TYPE_REF: usize = 0x01;
const TYPE_DEF: usize = 0x02;
const FIELD: usize = 0x04;
const METHOD_DEF: usize = 0x06;
const MODULE_REF: usize = 0x1A;
const TYPE_SPEC: usize = 0x1B;
const ASSEMBLY_REF: usize = 0x23;
const TABLES: usize = 64;
const VISIBILITY: u32 = 0x07;
const PUBLIC: u32 = 0x01;

#[derive(Clone, Copy)]
struct Image<'a>(&'a [u8]);

impl<'a> Image<'a> {
    fn from(self, start: usize) -> Option<Self> {
        self.0.get(start..).map(Self)
    }

    fn u16(self, at: usize) -> Option<usize> {
        let bytes = self.0.get(at..)?.first_chunk()?;
        Some(usize::from(u16::from_le_bytes(*bytes)))
    }

    fn u32(self, at: usize) -> Option<u32> {
        let bytes = self.0.get(at..)?.first_chunk()?;
        Some(u32::from_le_bytes(*bytes))
    }

    fn size(self, at: usize) -> Option<usize> {
        usize::try_from(self.u32(at)?).ok()
    }

    fn index(self, at: usize, width: usize) -> Option<usize> {
        if width == 2 {
            self.u16(at)
        } else {
            self.size(at)
        }
    }

    fn text(self, at: usize) -> Option<&'a str> {
        let bytes = self.0.get(at..)?;
        let end = bytes.iter().position(|&byte| byte == 0)?;
        str::from_utf8(bytes.get(..end)?).ok()
    }
}

struct Streams<'a> {
    strings: Image<'a>,
    tables: Image<'a>,
}

pub(crate) fn public_namespaces(bytes: &[u8]) -> Option<BTreeSet<String>> {
    if !bytes.starts_with(b"MZ") {
        return Some(BTreeSet::new());
    }
    let metadata = metadata(Image(bytes))?;
    if metadata.0.is_empty() {
        return Some(BTreeSet::new());
    }
    type_namespaces(&streams(metadata)?)
}

fn metadata(image: Image<'_>) -> Option<Image<'_>> {
    let header = image.from(image.size(0x3C)?)?;
    let options = header.from(24)?;
    let options_size = header.u16(20)?;
    let directories = match options.u16(0)? {
        0x10B => 96,
        0x20B => 112,
        _ => return None,
    };
    let entry = directories + CLI_HEADER * 8;
    if entry + 8 > options_size || options.u32(entry)? == 0 {
        return Some(Image(&[]));
    }
    let sections = options.from(options_size)?;
    let count = header.u16(6)?;
    let place = |address: usize| {
        (0..count).find_map(|section| {
            let row = sections.from(section * 40)?;
            let offset = address.checked_sub(row.size(12)?)?;
            (offset < row.size(16)?).then_some(row.size(20)? + offset)
        })
    };
    let cli = image.from(place(options.size(entry)?)?)?;
    image.from(place(cli.size(8)?)?)
}

fn streams(metadata: Image<'_>) -> Option<Streams<'_>> {
    let mut row = 16 + metadata.size(12)?;
    let count = metadata.u16(row + 2)?;
    row += 4;
    let (mut strings, mut tables) = (None, None);
    for _ in 0..count {
        let name = metadata.text(row + 8)?;
        let stream = metadata.from(metadata.size(row)?)?;
        match name {
            "#Strings" => strings = Some(stream),
            "#~" => tables = Some(stream),
            _ => {}
        }
        row += 8 + (name.len() + 1).next_multiple_of(4);
    }
    Some(Streams {
        strings: strings?,
        tables: tables?,
    })
}

fn type_namespaces(streams: &Streams<'_>) -> Option<BTreeSet<String>> {
    let tables = streams.tables;
    let mut rows = [0_usize; TABLES];
    let mut at = 24;
    for (table, count) in rows.iter_mut().enumerate() {
        if (tables.0.get(8 + table / 8)? >> (table % 8)) & 1 == 1 {
            *count = tables.size(at)?;
            at += 4;
        }
    }
    let count = |table: usize| rows.get(table).copied().unwrap_or_default();
    let heaps = tables.0.get(6)?;
    let heap = |bit: u8| if (heaps >> bit) & 1 == 1 { 4 } else { 2 };
    let index = |targets: &[usize], tag_bits: u32| {
        let most = targets.iter().map(|&table| count(table)).max();
        if most.unwrap_or_default() < 1 << (16 - tag_bits) {
            2
        } else {
            4
        }
    };
    let string = heap(0);
    let module = 2 + string + 3 * heap(1);
    let scope = index(&[MODULE, MODULE_REF, ASSEMBLY_REF, TYPE_REF], 2);
    let referenced = scope + 2 * string;
    let defined = 4
        + 2 * string
        + index(&[TYPE_DEF, TYPE_REF, TYPE_SPEC], 2)
        + index(&[FIELD], 0)
        + index(&[METHOD_DEF], 0);
    at += module * count(MODULE) + referenced * count(TYPE_REF);
    let mut found = BTreeSet::new();
    for row in 0..count(TYPE_DEF) {
        let entry = tables.from(at + row * defined)?;
        if entry.u32(0)? & VISIBILITY == PUBLIC {
            let namespace = streams.strings.text(entry.index(4 + string, string)?)?;
            if !namespace.is_empty() {
                let _new = found.insert(namespace.to_owned());
            }
        }
    }
    Some(found)
}
