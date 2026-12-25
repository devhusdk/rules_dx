#[derive(Debug)]
pub struct KindSpec<Kind: 'static> {
    pub kind: Kind,
    pub max: Option<usize>,
    pub min: usize,
    pub name: &'static str,
    pub usage: &'static str,
}

impl<Kind> KindSpec<Kind> {
    #[inline]
    #[must_use]
    pub const fn arity_error(&self) -> ParseError {
        ParseError::Arity {
            name: self.name,
            usage: self.usage,
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum ParseError {
    Arity {
        name: &'static str,
        usage: &'static str,
    },
    BadFlag(String),
    UnknownKind,
}

#[derive(Debug)]
pub struct ToolArgs<Kind: 'static> {
    pub kinds: &'static [KindSpec<Kind>],
    pub prog: &'static str,
}

impl<Kind> ToolArgs<Kind> {
    #[inline]
    #[must_use]
    pub fn spec(&self, name: &str) -> Option<&'static KindSpec<Kind>> {
        self.kinds.iter().find(|spec| spec.name == name)
    }

    #[inline]
    pub fn split<'argv>(
        &self,
        argv: &'argv [String],
    ) -> Result<(&'static KindSpec<Kind>, &'argv [String]), ParseError> {
        let [_prog, name, rest @ ..] = argv else {
            return Err(ParseError::UnknownKind);
        };
        let spec = self.spec(name).ok_or(ParseError::UnknownKind)?;
        if rest.len() < spec.min || spec.max.is_some_and(|max| rest.len() > max) {
            return Err(spec.arity_error());
        }
        Ok((spec, rest))
    }

    #[inline]
    #[must_use]
    pub fn usage(&self) -> String {
        self.kinds
            .iter()
            .map(|spec| format!("{} {} {}", self.prog, spec.name, spec.usage))
            .collect::<Vec<_>>()
            .join("\n       ")
    }

    #[inline]
    #[must_use]
    pub fn report(&self, error: &ParseError) -> i32 {
        match error {
            ParseError::UnknownKind => crate::bin_error(format!("usage: {}", self.usage())),
            ParseError::Arity { name, usage } => {
                crate::bin_usage(&format!("{} {name}", self.prog), usage)
            }
            ParseError::BadFlag(message) => crate::bin_error(message),
        }
    }
}
