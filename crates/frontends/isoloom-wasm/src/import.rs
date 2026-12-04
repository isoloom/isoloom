//! A Compose file as something to draw: Isoloom's own import drafts the spec
//! (`isoloom_import::compose`), and the draft is read back as the networks and machines an
//! editor places, with the import's notes on what the file said that the drawing doesn't carry.

use serde::{Deserialize, Serialize};
use serde_yaml_ng::Value;

/// A Compose file drafted for an editor, or why it couldn't be.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Imported {
    /// Whether the file was read.
    pub ok: bool,
    /// Why not, when it wasn't.
    pub error: Option<String>,
    /// The project's name.
    pub name: String,
    /// The drafted `isoloom.yml`.
    pub yaml: String,
    /// Its networks, in the draft's order.
    pub networks: Vec<ImportedNetwork>,
    /// Its machines, in the draft's order.
    pub machines: Vec<ImportedMachine>,
    /// What the file said that the draft doesn't carry as it was.
    pub notes: Vec<ImportedNote>,
}

/// A network of the draft.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedNetwork {
    /// Its name.
    pub name: String,
    /// Its addresses (`10.88.1.0/24`).
    pub cidr: String,
    /// Whether its machines reach the internet.
    pub internet: bool,
}

/// A machine of the draft: a container.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedMachine {
    /// Its name.
    pub name: String,
    /// The image it runs; empty when the service builds its own.
    pub image: String,
    /// The folder its image is built from, when the service builds one.
    pub build: Option<String>,
    /// The ports it listens on.
    pub ports: Vec<u16>,
    /// The networks it is on, by name.
    pub networks: Vec<String>,
}

/// Something the Compose file said, and what became of it.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ImportedNote {
    /// Where in the file (`services.web.ports`).
    pub at: String,
    /// What became of it, as a heading (`Belongs in the image`).
    pub kind: String,
    /// The note.
    pub text: String,
}

/// The Compose file `text`, drafted: `fallback` names the project when the file doesn't, `source` is
/// how the file is called.
#[must_use]
pub(crate) fn import_compose(text: &str, fallback: &str, source: &str) -> Imported {
    let draft = match isoloom_import::compose::draft(text, fallback, source) {
        Ok(draft) => draft,
        Err(e) => {
            return Imported {
                error: Some(e.to_string()),
                ..Imported::default()
            };
        }
    };
    let spec: Value = match serde_yaml_ng::from_str(&draft.yaml) {
        Ok(spec) => spec,
        Err(e) => {
            return Imported {
                error: Some(format!("reading the draft back: {e}")),
                ..Imported::default()
            };
        }
    };
    Imported {
        ok: true,
        error: None,
        name: text_at(&spec, "name").unwrap_or(fallback).to_owned(),
        networks: entries(&spec, "networks").map(|(name, n)| network(name, n)).collect(),
        machines: entries(&spec, "machines").map(|(name, m)| machine(name, m)).collect(),
        notes: draft
            .notes
            .iter()
            .map(|n| ImportedNote {
                at: n.at.clone(),
                kind: n.kind.title().to_owned(),
                text: n.text.clone(),
            })
            .collect(),
        yaml: draft.yaml,
    }
}

fn text_at<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}

/// The named entries of the map at `key`, in the file's order; none when there is no such map.
fn entries<'a>(v: &'a Value, key: &str) -> impl Iterator<Item = (&'a str, &'a Value)> {
    v.get(key)
        .and_then(Value::as_mapping)
        .into_iter()
        .flatten()
        .filter_map(|(k, v)| Some((k.as_str()?, v)))
}

fn network(name: &str, n: &Value) -> ImportedNetwork {
    ImportedNetwork {
        name: name.to_owned(),
        cidr: text_at(n, "cidr").unwrap_or_default().to_owned(),
        internet: n.get("internet").and_then(Value::as_bool).unwrap_or(true),
    }
}

fn machine(name: &str, m: &Value) -> ImportedMachine {
    let app = m.get("app");
    let of_app = |key| app.and_then(|a| text_at(a, key)).map(str::to_owned);
    ImportedMachine {
        name: name.to_owned(),
        image: of_app("image").unwrap_or_default(),
        build: of_app("build"),
        ports: entries(m, "ports").filter_map(|(_, p)| port(p)).collect(),
        networks: entries(m, "networks").map(|(n, _)| n.to_owned()).collect(),
    }
}

/// A port as the draft writes it: a number, or a map with its `port`.
fn port(p: &Value) -> Option<u16> {
    let n = p.as_u64().or_else(|| p.get("port").and_then(Value::as_u64))?;
    u16::try_from(n).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHOP: &str = "services:\n  web:\n    image: nginx:1.27\n    ports: [\"8080:80\"]\n    networks: [front, back]\n  db:\n    image: postgres:16\n    networks: [back]\n  job:\n    build: ./app\nnetworks:\n  front:\n  back:\n    internal: true\n";

    #[test]
    fn a_compose_file_becomes_networks_and_machines_to_draw() {
        let lab = import_compose(SHOP, "shop", "compose.yaml");
        assert!(lab.ok, "{:?}", lab.error);
        assert_eq!(lab.name, "shop");
        let nets: Vec<_> = lab.networks.iter().map(|n| (n.name.as_str(), n.internet)).collect();
        assert_eq!(nets, [("front", true), ("back", false), ("net", true)]);
        let web = &lab.machines[0];
        assert_eq!(
            (web.name.as_str(), web.image.as_str(), web.ports.as_slice()),
            ("web", "nginx:1.27", [80].as_slice())
        );
        assert_eq!(web.networks, ["front", "back"]);
        assert_eq!(lab.machines[2].build.as_deref(), Some("app"));
        assert!(lab.notes.iter().any(|n| n.at == "services.web.ports"));
    }

    #[test]
    fn a_file_that_is_not_compose_says_why() {
        let lab = import_compose("hello: world\n", "x", "compose.yaml");
        assert!(!lab.ok);
        assert!(lab.error.is_some());
        assert_eq!(lab.machines, []);
    }
}
