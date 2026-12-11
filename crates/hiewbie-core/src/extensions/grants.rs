//! What the user decided about the protected effects of extensions.

use super::{AnalysisManifest, hex_digest, parse_digest, valid_id};
use crate::Error;

/// What the user decided about one protected effect of an extension.
#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Do it without asking.
    Allow,
    /// Refuse it without asking.
    Deny,
}

/// The effect a decision is about. A decision about one never counts for
/// another.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Permission<'a> {
    /// Apply the changes that the module proposes.
    Edits,
    /// Send requests to this origin.
    Requests(&'a str),
}

impl Permission<'_> {
    fn origin(self) -> Option<String> {
        match self {
            Self::Edits => None,
            Self::Requests(origin) => Some(origin.to_owned()),
        }
    }

    fn check(self, manifest: &AnalysisManifest) -> Result<(), Error> {
        let (declared, missing) = match self {
            Self::Edits => (manifest.edits.is_some(), "an edit capability"),
            Self::Requests(origin) => (
                manifest.origins.iter().any(|declared| declared == origin),
                "requests to this server",
            ),
        };
        if declared {
            Ok(())
        } else {
            Err(Error::Analysis(format!(
                "The extension does not declare {missing}"
            )))
        }
    }
}

/// A saved decision as a frontend stores it between sessions.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct SavedDecision {
    pub id: String,
    /// Lowercase hexadecimal SHA-256 of the module.
    pub sha256: String,
    /// The server a decision about requests is for; none for edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    pub decision: Decision,
}

#[derive(Clone, Debug)]
struct Grant {
    id: String,
    sha256: [u8; 32],
    origin: Option<String>,
    decision: Decision,
}

impl Grant {
    fn new(manifest: &AnalysisManifest, permission: Permission<'_>, decision: Decision) -> Self {
        Self {
            id: manifest.id.clone(),
            sha256: manifest.sha256,
            origin: permission.origin(),
            decision,
        }
    }

    fn is_for(&self, manifest: &AnalysisManifest, permission: Permission<'_>) -> bool {
        self.id == manifest.id
            && self.sha256 == manifest.sha256
            && match permission {
                Permission::Edits => self.origin.is_none(),
                Permission::Requests(origin) => self.origin.as_deref() == Some(origin),
            }
    }

    /// Whether a new decision for the same ID takes the place of this one:
    /// the same effect, or another module under that ID.
    fn is_replaced_by(&self, new: &Self) -> bool {
        self.id == new.id && (self.sha256 != new.sha256 || self.origin == new.origin)
    }
}

/// Decisions about protected effects. Each belongs to one module artifact,
/// the extension ID together with the module SHA-256, and to one effect. So a
/// changed module asks again, and so does another server. A session decision
/// ends on unload or when the session ends. A saved decision lasts until it is
/// forgotten; the frontend stores it.
#[derive(Clone, Debug, Default)]
pub struct Grants {
    session: Vec<Grant>,
    saved: Vec<Grant>,
}

/// Session decisions, and saved ones.
pub const MAX_DECISIONS: usize = 128;

impl Grants {
    /// The decision for this exact artifact and effect, or `None` to ask. A
    /// session decision comes before a saved one.
    pub fn decision(
        &self,
        manifest: &AnalysisManifest,
        permission: Permission<'_>,
    ) -> Option<Decision> {
        self.session
            .iter()
            .chain(&self.saved)
            .find(|grant| grant.is_for(manifest, permission))
            .map(|grant| grant.decision)
    }

    /// Whether the decision for this artifact and effect is a saved one.
    pub fn is_saved(&self, manifest: &AnalysisManifest, permission: Permission<'_>) -> bool {
        let is_for = |grant: &Grant| grant.is_for(manifest, permission);
        self.saved.iter().any(is_for) && !self.session.iter().any(is_for)
    }

    /// Whether there is any decision for this artifact, so that the user can
    /// forget it.
    pub fn any(&self, manifest: &AnalysisManifest) -> bool {
        self.session
            .iter()
            .chain(&self.saved)
            .any(|grant| grant.id == manifest.id && grant.sha256 == manifest.sha256)
    }

    /// The decision that covers every server of the module, if there is one.
    pub fn requests(&self, manifest: &AnalysisManifest) -> Option<Decision> {
        let mut decisions = manifest
            .origins
            .iter()
            .map(|origin| self.decision(manifest, Permission::Requests(origin)));
        let first = decisions.next()??;
        decisions.all(|other| other == Some(first)).then_some(first)
    }

    /// Save a decision about an effect that the manifest declares. The caller
    /// stores [`Self::saved`] afterwards.
    pub fn save(
        &mut self,
        manifest: &AnalysisManifest,
        permission: Permission<'_>,
        decision: Decision,
    ) -> Result<(), Error> {
        permission.check(manifest)?;
        let grant = Grant::new(manifest, permission, decision);
        self.session.retain(|old| !old.is_replaced_by(&grant));
        add(&mut self.saved, grant)
    }

    /// Record a decision about an effect that the manifest declares, until
    /// [`Self::revoke`].
    pub fn set(
        &mut self,
        manifest: &AnalysisManifest,
        permission: Permission<'_>,
        decision: Decision,
    ) -> Result<(), Error> {
        permission.check(manifest)?;
        add(
            &mut self.session,
            Grant::new(manifest, permission, decision),
        )
    }

    /// Replace the saved decisions with stored ones. Invalid or duplicate
    /// records reject the whole set and keep the current one.
    pub fn restore(&mut self, records: &[SavedDecision]) -> Result<(), Error> {
        let invalid = |reason: &str| Error::Analysis(format!("Invalid saved decision: {reason}"));
        if records.len() > MAX_DECISIONS {
            return Err(too_many());
        }
        let mut saved = Vec::<Grant>::with_capacity(records.len());
        for record in records {
            if !valid_id(&record.id) {
                return Err(invalid("expected an extension ID"));
            }
            let grant = Grant {
                id: record.id.clone(),
                sha256: parse_digest(&record.sha256)
                    .ok_or_else(|| invalid("expected a SHA-256"))?,
                origin: record.origin.clone(),
                decision: record.decision,
            };
            if let Some(origin) = &grant.origin
                && !super::valid_origin(origin)
            {
                return Err(invalid("expected a server"));
            }
            if saved.iter().any(|old| old.is_replaced_by(&grant)) {
                return Err(invalid("duplicate extension ID"));
            }
            saved.push(grant);
        }
        self.saved = saved;
        Ok(())
    }

    /// The saved decisions to store, in the order they were made.
    pub fn saved(&self) -> Vec<SavedDecision> {
        self.saved
            .iter()
            .map(|grant| SavedDecision {
                id: grant.id.clone(),
                sha256: hex_digest(&grant.sha256),
                origin: grant.origin.clone(),
                decision: grant.decision,
            })
            .collect()
    }

    /// Remove every session and saved decision for an extension ID. Returns
    /// whether a saved decision was removed.
    pub fn forget(&mut self, id: &str) -> bool {
        self.revoke(id);
        let before = self.saved.len();
        self.saved.retain(|grant| grant.id != id);
        self.saved.len() != before
    }

    /// End the session decisions for an extension ID, as an unload does.
    /// Saved decisions stay until [`Self::forget`].
    pub fn revoke(&mut self, id: &str) {
        self.session.retain(|grant| grant.id != id);
    }
}

fn add(grants: &mut Vec<Grant>, grant: Grant) -> Result<(), Error> {
    let others = grants.iter().filter(|old| !old.is_replaced_by(&grant));
    if others.count() >= MAX_DECISIONS {
        return Err(too_many());
    }
    grants.retain(|old| !old.is_replaced_by(&grant));
    grants.push(grant);
    Ok(())
}

fn too_many() -> Error {
    Error::LimitExceeded {
        resource: "extension decisions",
        limit: MAX_DECISIONS,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extensions::Descriptor;

    const OTHER: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
    const DIGEST: &str = "979924ec78e0e97aec8c3fffbe2c6cbd59720e32240c0387925473e63e967a05";
    const FIRST: Permission<'_> = Permission::Requests("https://one.example");
    const SECOND: Permission<'_> = Permission::Requests("https://two.example:8443");

    fn manifest(digest: &str) -> AnalysisManifest {
        let text = format!(
            "hiewbie-extension 2\nid=asks\nname=Asks\nversion=1\nmodule=asks.wasm\n\
             sha256={digest}\ninput=window\nhttp=https://one.example\n\
             http=https://two.example:8443\ncapability=edit\n"
        );
        match Descriptor::parse(&text).unwrap() {
            Descriptor::Analysis(manifest) => *manifest,
            Descriptor::Operation(_) => panic!("expected an analysis manifest"),
        }
    }

    /// The same module without anything that needs a decision.
    fn plain() -> AnalysisManifest {
        AnalysisManifest {
            edits: None,
            origins: Vec::new(),
            ..manifest(DIGEST)
        }
    }

    #[test]
    fn a_decision_belongs_to_one_artifact_and_one_effect() {
        let asks = manifest(DIGEST);
        let mut grants = Grants::default();
        assert_eq!(grants.decision(&asks, Permission::Edits), None);
        grants
            .set(&asks, Permission::Edits, Decision::Allow)
            .unwrap();
        grants.set(&asks, FIRST, Decision::Deny).unwrap();
        assert_eq!(
            grants.decision(&asks, Permission::Edits),
            Some(Decision::Allow)
        );
        assert_eq!(grants.decision(&asks, FIRST), Some(Decision::Deny));
        assert_eq!(grants.decision(&asks, SECOND), None);
        grants.set(&asks, FIRST, Decision::Allow).unwrap();
        assert_eq!(grants.decision(&asks, FIRST), Some(Decision::Allow));

        // A different module under the same ID is a different artifact, and
        // its first decision ends those for the old one.
        let changed = manifest(OTHER);
        assert_eq!(grants.decision(&changed, FIRST), None);
        assert!(grants.any(&asks) && !grants.any(&changed));
        grants.set(&changed, SECOND, Decision::Allow).unwrap();
        assert!(!grants.any(&asks));

        // Nobody can grant what a manifest does not declare.
        for permission in [Permission::Edits, FIRST] {
            assert!(grants.set(&plain(), permission, Decision::Allow).is_err());
            assert!(grants.save(&plain(), permission, Decision::Allow).is_err());
        }
        let elsewhere = Permission::Requests("https://three.example");
        assert!(grants.set(&asks, elsewhere, Decision::Allow).is_err());

        grants.revoke("asks");
        assert_eq!(grants.decision(&changed, SECOND), None);
        for index in 0..MAX_DECISIONS {
            let other = AnalysisManifest {
                id: format!("id-{index}"),
                ..asks.clone()
            };
            grants
                .set(&other, Permission::Edits, Decision::Allow)
                .unwrap();
        }
        assert!(grants.set(&asks, FIRST, Decision::Allow).is_err());
    }

    #[test]
    fn saved_decisions_survive_unload_round_trip_and_are_forgotten_explicitly() {
        let asks = manifest(DIGEST);
        let mut grants = Grants::default();
        grants
            .save(&asks, Permission::Edits, Decision::Allow)
            .unwrap();
        grants.save(&asks, SECOND, Decision::Deny).unwrap();
        assert!(grants.is_saved(&asks, Permission::Edits));
        assert!(!grants.is_saved(&asks, FIRST));
        // Unload ends session decisions only.
        grants.revoke(&asks.id);
        assert_eq!(
            grants.decision(&asks, Permission::Edits),
            Some(Decision::Allow)
        );
        // A session decision takes precedence until it ends.
        grants
            .set(&asks, Permission::Edits, Decision::Deny)
            .unwrap();
        assert_eq!(
            grants.decision(&asks, Permission::Edits),
            Some(Decision::Deny)
        );
        assert!(!grants.is_saved(&asks, Permission::Edits));
        grants.revoke(&asks.id);

        let records = grants.saved();
        let record = |origin: Option<&str>, decision| SavedDecision {
            id: "asks".into(),
            sha256: DIGEST.into(),
            origin: origin.map(Into::into),
            decision,
        };
        assert_eq!(
            records,
            [
                record(None, Decision::Allow),
                record(Some("https://two.example:8443"), Decision::Deny),
            ]
        );
        let mut restored = Grants::default();
        restored.restore(&records).unwrap();
        assert_eq!(restored.decision(&asks, SECOND), Some(Decision::Deny));
        // A changed module does not match the saved artifact, and saving one
        // decision for it removes all for the old one.
        let changed = manifest(OTHER);
        assert_eq!(restored.decision(&changed, SECOND), None);
        restored.save(&changed, FIRST, Decision::Deny).unwrap();
        assert_eq!(restored.saved().len(), 1);
        assert!(!restored.any(&asks));
        assert!(restored.forget(&changed.id));
        assert!(!restored.forget(&changed.id));
        assert!(!restored.any(&changed));

        // Invalid records reject the whole set and keep the current one.
        restored.restore(&records).unwrap();
        for bad in [
            SavedDecision {
                sha256: DIGEST.to_uppercase(),
                ..records[0].clone()
            },
            SavedDecision {
                id: "Bad ID".into(),
                ..records[0].clone()
            },
            SavedDecision {
                origin: Some("https://two.example/path".into()),
                ..records[0].clone()
            },
        ] {
            assert!(restored.restore(&[bad]).is_err());
        }
        for duplicate in [
            [records[1].clone(), records[1].clone()],
            [
                records[0].clone(),
                SavedDecision {
                    sha256: OTHER.into(),
                    ..records[1].clone()
                },
            ],
        ] {
            assert!(restored.restore(&duplicate).is_err());
        }
        assert_eq!(restored.decision(&asks, SECOND), Some(Decision::Deny));
        let many = (0..=MAX_DECISIONS)
            .map(|index| SavedDecision {
                id: format!("id-{index}"),
                ..records[0].clone()
            })
            .collect::<Vec<_>>();
        assert!(restored.restore(&many).is_err());
        assert!(restored.restore(&many[1..]).is_ok());
        assert!(restored.save(&asks, FIRST, Decision::Allow).is_err());
    }
}
