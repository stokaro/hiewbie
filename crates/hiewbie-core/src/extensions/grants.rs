//! What the user decided about the protected effects of extensions.

use super::{AnalysisManifest, parse_digest, valid_id};
use crate::{Error, patch::hex};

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
    /// Run this command of the manifest with the program that has this identity.
    Program(&'a str, &'a [u8; 32]),
}

impl Permission<'_> {
    fn check(self, manifest: &AnalysisManifest) -> Result<(), Error> {
        let (declared, missing) = match self {
            Self::Edits => (manifest.edits.is_some(), "an edit capability"),
            Self::Requests(origin) => (
                manifest.origins.iter().any(|declared| declared == origin),
                "requests to this server",
            ),
            Self::Program(command, _) => (
                manifest.programs.iter().any(|declared| declared == command),
                "this program",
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
    /// Lowercase hexadecimal SHA-256 of the complete `.hxe` artifact.
    pub sha256: String,
    /// The server a decision about requests is for.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub origin: Option<String>,
    /// The program a decision is for. Without this and a server, it is for edits.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub program: Option<SavedProgram>,
    pub decision: Decision,
}

/// The program of a saved decision.
#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct SavedProgram {
    /// As the manifest writes it, with the arguments.
    pub command: String,
    /// Lowercase hexadecimal SHA-256 of the path and the content, so that the
    /// record does not name a path.
    pub sha256: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
enum Effect {
    Edits,
    Requests(String),
    Program(String, [u8; 32]),
}

impl Effect {
    /// Whether both are about the same thing, even if the program changed.
    fn same_subject(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Program(command, _), Self::Program(other, _)) => command == other,
            _ => self == other,
        }
    }
}

impl From<Permission<'_>> for Effect {
    fn from(permission: Permission<'_>) -> Self {
        match permission {
            Permission::Edits => Self::Edits,
            Permission::Requests(origin) => Self::Requests(origin.to_owned()),
            Permission::Program(command, identity) => Self::Program(command.to_owned(), *identity),
        }
    }
}

#[derive(Clone, Debug)]
struct Grant {
    id: String,
    sha256: [u8; 32],
    effect: Effect,
    decision: Decision,
}

impl Grant {
    fn new(manifest: &AnalysisManifest, permission: Permission<'_>, decision: Decision) -> Self {
        Self {
            id: manifest.id.clone(),
            sha256: manifest.identity.sha256,
            effect: permission.into(),
            decision,
        }
    }

    fn is_about(&self, manifest: &AnalysisManifest) -> bool {
        self.id == manifest.id && self.sha256 == manifest.identity.sha256
    }

    fn is_for(&self, manifest: &AnalysisManifest, permission: Permission<'_>) -> bool {
        self.is_about(manifest)
            && match (&self.effect, permission) {
                (Effect::Edits, Permission::Edits) => true,
                (Effect::Requests(origin), Permission::Requests(other)) => origin == other,
                (Effect::Program(command, identity), Permission::Program(other, found)) => {
                    command == other && identity == found
                }
                _ => false,
            }
    }

    /// Whether a new decision for the same ID takes the place of this one:
    /// the same effect, or another artifact under that ID.
    fn is_replaced_by(&self, new: &Self) -> bool {
        self.id == new.id && (self.sha256 != new.sha256 || self.effect.same_subject(&new.effect))
    }
}

/// Decisions about protected effects. Each belongs to one complete artifact,
/// the extension ID together with its SHA-256, and to one effect. Changed code
/// or metadata asks again, and so does another server or a changed program.
/// A session decision ends on unload or when the session ends. A saved decision
/// lasts until it is forgotten; the frontend stores it.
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
            .any(|grant| grant.is_about(manifest))
    }

    /// Every decision about a program for this artifact, as the command, the
    /// identity of the program and the decision. Session decisions come first.
    pub fn programs<'a>(
        &'a self,
        manifest: &'a AnalysisManifest,
    ) -> impl Iterator<Item = (&'a str, &'a [u8; 32], Decision)> {
        self.session
            .iter()
            .chain(&self.saved)
            .filter(|grant| grant.is_about(manifest))
            .filter_map(|grant| match &grant.effect {
                Effect::Program(command, identity) => {
                    Some((command.as_str(), identity, grant.decision))
                }
                _ => None,
            })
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
            let digest = |text| parse_digest(text).ok_or_else(|| invalid("expected a SHA-256"));
            let effect = match (&record.origin, &record.program) {
                (None, None) => Effect::Edits,
                (Some(origin), None) if super::valid_origin(origin) => {
                    Effect::Requests(origin.clone())
                }
                (None, Some(program)) if super::valid_command(&program.command) => {
                    Effect::Program(program.command.clone(), digest(&program.sha256)?)
                }
                _ => return Err(invalid("expected a server or a program")),
            };
            let grant = Grant {
                id: record.id.clone(),
                sha256: digest(&record.sha256)?,
                effect,
                decision: record.decision,
            };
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
                sha256: hex(&grant.sha256),
                origin: match &grant.effect {
                    Effect::Requests(origin) => Some(origin.clone()),
                    _ => None,
                },
                program: match &grant.effect {
                    Effect::Program(command, identity) => Some(SavedProgram {
                        command: command.clone(),
                        sha256: hex(identity),
                    }),
                    _ => None,
                },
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
    const COMMAND: &str = "tool --brief {document}";
    const TOOL: Permission<'_> = Permission::Program(COMMAND, &[1; 32]);

    fn manifest(digest: &str) -> AnalysisManifest {
        let text = "hiewbie-extension 4\nkind=plugin\nid=asks\nname=Asks\nversion=1\n\
             input=document\nhttp=https://one.example\n\
             http=https://two.example:8443\nprogram=tool --brief {document}\n\
             capability=resize\n";
        match Descriptor::parse(text).unwrap() {
            Descriptor::Analysis(mut manifest) => {
                manifest.identity.sha256 = super::super::parse_digest(digest).unwrap();
                *manifest
            }
            _ => panic!("expected an analysis manifest"),
        }
    }

    /// The same module without anything that needs a decision.
    fn plain() -> AnalysisManifest {
        AnalysisManifest {
            edits: None,
            origins: Vec::new(),
            programs: Vec::new(),
            actions: Vec::new(),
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
        for permission in [Permission::Edits, FIRST, TOOL] {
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
    fn a_changed_program_asks_again() {
        let asks = manifest(DIGEST);
        let changed = Permission::Program(COMMAND, &[2; 32]);
        let mut grants = Grants::default();
        grants.save(&asks, TOOL, Decision::Allow).unwrap();
        grants.save(&asks, FIRST, Decision::Deny).unwrap();
        assert_eq!(grants.decision(&asks, TOOL), Some(Decision::Allow));
        assert_eq!(grants.decision(&asks, changed), None);
        let other = Permission::Program("tool", &[1; 32]);
        assert!(grants.save(&asks, other, Decision::Allow).is_err());

        let records = grants.saved();
        let program = records[0].program.clone().unwrap();
        assert_eq!(program.command, COMMAND);
        assert_eq!(program.sha256, "01".repeat(32));
        let mut restored = Grants::default();
        restored.restore(&records).unwrap();
        assert_eq!(restored.saved(), records);
        assert_eq!(
            restored.programs(&asks).collect::<Vec<_>>(),
            [(COMMAND, &[1; 32], Decision::Allow)]
        );
        // The decision about the changed program takes the place of the old one.
        restored.save(&asks, changed, Decision::Deny).unwrap();
        assert_eq!(restored.decision(&asks, TOOL), None);
        assert_eq!(restored.saved().len(), 2);

        for (command, sha256, origin) in [
            ("/bin/tool", program.sha256.clone(), None),
            (COMMAND, "01".into(), None),
            (
                COMMAND,
                program.sha256.clone(),
                Some("https://one.example".into()),
            ),
        ] {
            let bad = SavedDecision {
                program: Some(SavedProgram {
                    command: command.into(),
                    sha256,
                }),
                origin,
                ..records[0].clone()
            };
            assert!(restored.restore(&[bad]).is_err(), "{command}");
        }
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
            program: None,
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
