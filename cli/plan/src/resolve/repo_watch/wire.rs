use alloc::collections::{BTreeMap, BTreeSet};
use core::fmt;
use core::marker::PhantomData;
use std::collections::HashMap;

use serde::de::{self, Deserializer, MapAccess, SeqAccess, Visitor};
use serde::ser::Serializer;
use serde::{Deserialize, Serialize};

use super::{EnvSeen, Kind, Paths, WatchTable};

#[derive(Default)]
struct Pool<'a> {
    index: HashMap<&'a str, u32>,
    names: Vec<&'a str>,
}

impl<'a> Pool<'a> {
    fn of(&mut self, name: &'a str) -> u32 {
        let next = u32::try_from(self.names.len()).unwrap_or(u32::MAX);
        *self.index.entry(name).or_insert_with(|| {
            self.names.push(name);
            next
        })
    }

    fn set(&mut self, names: &'a BTreeSet<String>) -> Vec<u32> {
        names.iter().map(|name| self.of(name)).collect()
    }

    fn paths(&mut self, paths: &'a Paths) -> Vec<(u32, Kind)> {
        paths
            .iter()
            .map(|(path, kind)| (self.of(path), *kind))
            .collect()
    }
}

#[derive(Serialize)]
struct Out<'a> {
    deps: Vec<(u32, Vec<u32>)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    env: Vec<(u32, &'a BTreeSet<String>)>,
    linked: Vec<(u32, Vec<(u32, Kind)>)>,
    live: Vec<u32>,
    names: Vec<&'a str>,
    opaque: Vec<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    partial: &'a Option<EnvSeen>,
    recorded: Vec<(u32, Vec<(u32, Kind)>)>,
    #[serde(skip_serializing_if = "str::is_empty")]
    salt: &'a str,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    seen: &'a BTreeMap<String, String>,
}

impl Serialize for WatchTable {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut pool = Pool::default();
        let deps = self
            .deps
            .iter()
            .map(|(repo, deps)| (pool.of(repo), pool.set(deps)))
            .collect();
        let env = self
            .env
            .iter()
            .map(|(repo, names)| (pool.of(repo), names))
            .collect();
        let linked = self
            .linked
            .iter()
            .map(|(repo, paths)| (pool.of(repo), pool.paths(paths)))
            .collect();
        let live = pool.set(&self.live);
        let opaque = pool.set(&self.opaque);
        let recorded = self
            .recorded
            .iter()
            .map(|(repo, paths)| (pool.of(repo), pool.paths(paths)))
            .collect();
        Out {
            deps,
            env,
            linked,
            live,
            names: pool.names,
            opaque,
            partial: &self.partial,
            recorded,
            salt: &self.salt,
            seen: &self.seen,
        }
        .serialize(serializer)
    }
}

enum Name {
    At(usize),
    Text(String),
}

impl<'de> Deserialize<'de> for Name {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Of;
        impl Visitor<'_> for Of {
            type Value = Name;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a name or its index")
            }

            fn visit_u64<E: de::Error>(self, v: u64) -> Result<Name, E> {
                usize::try_from(v)
                    .map(Name::At)
                    .map_err(|_ignored| E::custom("index out of range"))
            }

            fn visit_str<E: de::Error>(self, v: &str) -> Result<Name, E> {
                Ok(Name::Text(v.to_owned()))
            }

            fn visit_string<E: de::Error>(self, v: String) -> Result<Name, E> {
                Ok(Name::Text(v))
            }
        }
        deserializer.deserialize_any(Of)
    }
}

struct Pairs<V>(Vec<(Name, V)>);

impl<V> Default for Pairs<V> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<'de, V: Deserialize<'de>> Deserialize<'de> for Pairs<V> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Of<V>(PhantomData<V>);
        impl<'de, V: Deserialize<'de>> Visitor<'de> for Of<V> {
            type Value = Pairs<V>;

            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a map or a list of pairs")
            }

            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Pairs<V>, A::Error> {
                let mut pairs = Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some(pair) = map.next_entry::<Name, V>()? {
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }

            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Pairs<V>, A::Error> {
                let mut pairs = Vec::with_capacity(seq.size_hint().unwrap_or(0));
                while let Some(pair) = seq.next_element::<(Name, V)>()? {
                    pairs.push(pair);
                }
                Ok(Pairs(pairs))
            }
        }
        deserializer.deserialize_any(Of(PhantomData))
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct In {
    deps: Pairs<Vec<Name>>,
    env: Pairs<BTreeSet<String>>,
    linked: Pairs<Vec<(Name, Kind)>>,
    live: Vec<Name>,
    names: Vec<String>,
    opaque: Vec<Name>,
    partial: Option<EnvSeen>,
    recorded: Pairs<Vec<(Name, Kind)>>,
    salt: String,
    seen: BTreeMap<String, String>,
}

struct Names(Vec<String>);

impl Names {
    fn name<E: de::Error>(&self, name: Name) -> Result<String, E> {
        match name {
            Name::At(at) => self
                .0
                .get(at)
                .cloned()
                .ok_or_else(|| E::custom("name index out of range")),
            Name::Text(text) => Ok(text),
        }
    }

    fn set<E: de::Error>(&self, names: Vec<Name>) -> Result<BTreeSet<String>, E> {
        names.into_iter().map(|name| self.name(name)).collect()
    }

    fn paths<E: de::Error>(
        &self,
        pairs: Pairs<Vec<(Name, Kind)>>,
    ) -> Result<BTreeMap<String, Paths>, E> {
        pairs
            .0
            .into_iter()
            .map(|(repo, paths)| {
                let paths = paths
                    .into_iter()
                    .map(|(path, kind)| Ok((self.name(path)?, kind)))
                    .collect::<Result<Paths, E>>()?;
                Ok((self.name(repo)?, paths))
            })
            .collect()
    }
}

impl<'de> Deserialize<'de> for WatchTable {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = In::deserialize(deserializer)?;
        let names = Names(wire.names);
        let deps = wire
            .deps
            .0
            .into_iter()
            .map(|(repo, deps)| Ok((names.name(repo)?, names.set(deps)?)))
            .collect::<Result<_, D::Error>>()?;
        let env = wire
            .env
            .0
            .into_iter()
            .map(|(repo, env)| Ok((names.name(repo)?, env)))
            .collect::<Result<_, D::Error>>()?;
        Ok(Self {
            deps,
            env,
            linked: names.paths(wire.linked)?,
            live: names.set(wire.live)?,
            opaque: names.set(wire.opaque)?,
            partial: wire.partial,
            recorded: names.paths(wire.recorded)?,
            salt: wire.salt,
            seen: wire.seen,
        })
    }
}
