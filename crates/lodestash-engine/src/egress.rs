//! What may leave this machine, and on whose say-so (AI-PIPELINE §5.1, v1 plan S10).
//!
//! One gate for every way bytes can go out — the cloud tagger, the REST plane, the MCP plane — so a
//! new entry point cannot quietly acquire its own policy. Three rules:
//!
//! - **Locality is parsed, not guessed** ([`lodestash_ai::endpoint`]). A loopback endpoint is this
//!   machine; everything else is somebody's network, free tier or not.
//! - **Consent is per modality and defaults to off.** A setting that predates these toggles is not
//!   read as permission, and metadata access never implies permission to upload the file.
//! - **Audio bytes do not leave.** Neither do pixels derived from audio: a spectrogram is evidence
//!   about the clip, and routing it to a remote model would be the prohibition with an extra step.
//!
//! **Agents** ([`agent_may_receive`], ADR-0032) are asked the same two questions with what the
//! person configured instead of a parsed endpoint: a master switch, then consent per modality for
//! each named destination. Which destination a request comes from cannot be established — every
//! agent caller presents the one bearer token, and a host's name in the MCP handshake is its own
//! say-so — so the most restrictive consent among the destinations answers every agent request.

use lodestash_ai::endpoint::{locality, Locality};
/// The one gate every outbound request passes: a process can be switched offline
/// ([`outbound::deny_all`]) and asked how many requests it tried ([`outbound::attempts`]).
pub use lodestash_ai::outbound;

use crate::config::AppConfig;

/// What kind of asset the bytes are of. Derived pixels answer for their source: a material's ball
/// and a model's render are images; a spectrogram is audio.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Modality {
    Image,
    Audio,
}

impl Modality {
    /// The modality of a `media_type.code`. `None` for a type with no bytes worth sending.
    pub fn of(media_code: &str) -> Option<Self> {
        match media_code {
            "image" | "texture" | "sprite" | "model_3d" | "material" => Some(Self::Image),
            "audio" => Some(Self::Audio),
            _ => None,
        }
    }

    /// The modality an agent's byte consent is asked for (ADR-0032): [`Self::of`], and a font —
    /// glyphs drawn as a picture — is visual. `None` for a type no consent covers, which is never
    /// released.
    pub fn for_agent(media_code: &str) -> Option<Self> {
        match media_code {
            "font" => Some(Self::Image),
            other => Self::of(other),
        }
    }

    /// The modality's name in agent consent: `visual` or `audio`.
    pub fn consent_name(self) -> &'static str {
        match self {
            Self::Image => "visual",
            Self::Audio => "audio",
        }
    }

    /// The destination field that consents to it: `visual_bytes` or `audio_bytes`.
    pub fn consent_field(self) -> &'static str {
        match self {
            Self::Image => "visual_bytes",
            Self::Audio => "audio_bytes",
        }
    }
}

/// Why bytes stayed here. Carries what the user would have to change, so a caller can say it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Denied {
    /// The endpoint is remote and this modality has no consent.
    NeedsConsent { host: String, modality: Modality },
    /// Audio bytes — including pixels derived from audio — never go to a remote endpoint.
    AudioNeverLeaves { host: String },
    /// An agent asked for bytes and the master switch (`mcp_bytes_enabled`) is off.
    AgentBytesOff,
    /// No agent destination is configured, so no consent exists to release anything under.
    NoAgentDestination,
    /// Some destination has not consented to this modality.
    AgentNeedsConsent { modality: Modality },
    /// The destination the agent was identified as, by its own token, has not consented to this
    /// modality (ADR-0044).
    DestinationNeedsConsent { modality: Modality },
    /// Audio, and a destination is marked remote.
    AgentAudioToRemote,
    /// The asset's type is covered by no consent.
    AgentNoModality { media_type: String },
}

impl Denied {
    /// The consent that is missing, as an agent refusal's `detail.missing_consent` names it.
    pub fn missing_consent(&self) -> &'static str {
        match self {
            Denied::NeedsConsent { .. } => "remote_image_bytes",
            Denied::AudioNeverLeaves { .. } => "audio_never_leaves",
            Denied::AgentBytesOff => "mcp_bytes_enabled",
            Denied::NoAgentDestination => "agent_destination",
            Denied::AgentNeedsConsent { modality }
            | Denied::DestinationNeedsConsent { modality } => modality.consent_field(),
            Denied::AgentAudioToRemote => "remote_audio",
            Denied::AgentNoModality { .. } => "modality",
        }
    }
}

impl std::fmt::Display for Denied {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Denied::NeedsConsent { host, modality } => write!(
                f,
                "sending {} to {host} needs consent in Settings — no request was made",
                match modality {
                    Modality::Image => "images",
                    Modality::Audio => "audio",
                }
            ),
            Denied::AudioNeverLeaves { host } => {
                write!(f, "audio is never uploaded, so nothing was sent to {host}")
            }
            Denied::AgentBytesOff => write!(
                f,
                "this agent may read metadata and links; asset bytes to agents are switched off \
                 (`mcp_bytes_enabled` in Settings)"
            ),
            Denied::NoAgentDestination => write!(
                f,
                "this agent may read metadata and links; no agent destination has byte consent \
                 (Settings, Model Context Protocol, agent destinations)"
            ),
            Denied::AgentNeedsConsent { modality } => write!(
                f,
                "this agent may read metadata and links; {} bytes need `{}` consent on every \
                 agent destination in Settings — which destination is asking cannot be told \
                 apart, so the most restrictive consent applies",
                modality.consent_name(),
                modality.consent_field()
            ),
            Denied::DestinationNeedsConsent { modality } => write!(
                f,
                "this agent may read metadata and links; its agent destination has no `{}` \
                 consent for {} bytes in Settings",
                modality.consent_field(),
                modality.consent_name()
            ),
            Denied::AgentAudioToRemote => write!(
                f,
                "this agent may read metadata and links; audio is never released to an agent \
                 destination marked remote in Settings — nor, to an agent its own token does not \
                 identify, while any destination is"
            ),
            Denied::AgentNoModality { media_type } => write!(
                f,
                "this agent may read metadata and links; no byte consent covers a {media_type} \
                 asset"
            ),
        }
    }
}

/// May the bytes of a `modality` asset go to `endpoint`?
///
/// A loopback endpoint is this machine and needs no consent. Anything else does, per modality, and
/// audio never does.
pub fn may_send(cfg: &AppConfig, endpoint: &str, modality: Modality) -> Result<(), Denied> {
    if locality(endpoint) == Locality::Loopback {
        return Ok(());
    }
    let host = lodestash_ai::endpoint::host_of(endpoint).unwrap_or_else(|| endpoint.to_string());
    match modality {
        Modality::Audio => Err(Denied::AudioNeverLeaves { host }),
        Modality::Image if cfg.remote_image_bytes => Ok(()),
        Modality::Image => Err(Denied::NeedsConsent {
            host,
            modality: Modality::Image,
        }),
    }
}

/// May an agent — REST or MCP, whatever it claims to be — receive the bytes of a `media_code`
/// asset (ADR-0032)?
///
/// A stdio connection proves the *client process* is local; it says nothing about the model behind
/// it, which is why this is a configured choice rather than an inference from the transport. In
/// order: the master switch; at least one destination; a modality the asset has; then every
/// destination's consent to it — the most restrictive, because the asking destination is unknown —
/// and, for audio, no destination marked remote.
pub fn agent_may_receive(cfg: &AppConfig, media_code: &str) -> Result<(), Denied> {
    agent_may_receive_as(cfg, None, media_code)
}

/// [`agent_may_receive`] for an agent identified as the destination `destination` by its own
/// token (ADR-0044) — then that destination's consent alone decides, and its own `remote` label;
/// `None` is an agent nothing identifies, and every destination's consent must agree. A
/// destination no longer in the list has no consent at all.
pub fn agent_may_receive_as(
    cfg: &AppConfig,
    destination: Option<&str>,
    media_code: &str,
) -> Result<(), Denied> {
    if !cfg.mcp_bytes_enabled {
        return Err(Denied::AgentBytesOff);
    }
    let mut destinations = cfg.destinations();
    if let Some(id) = destination {
        destinations.retain(|d| d.id == id);
    }
    if destinations.is_empty() {
        return Err(Denied::NoAgentDestination);
    }
    let Some(modality) = Modality::for_agent(media_code) else {
        return Err(Denied::AgentNoModality {
            media_type: media_code.to_string(),
        });
    };
    if modality == Modality::Audio && destinations.iter().any(|d| d.remote) {
        return Err(Denied::AgentAudioToRemote);
    }
    let consented = destinations.iter().all(|d| match modality {
        Modality::Image => d.visual_bytes,
        Modality::Audio => d.audio_bytes,
    });
    match (consented, destination) {
        (true, _) => Ok(()),
        (false, None) => Err(Denied::AgentNeedsConsent { modality }),
        (false, Some(_)) => Err(Denied::DestinationNeedsConsent { modality }),
    }
}

/// May an agent receive the bytes of *any* asset now? Asked before an asset is even looked up, so
/// with nothing released an agent learns nothing from a byte route but the refusal: the master
/// switch, then a destination, then — when no modality is released — the visual refusal.
pub fn agent_may_receive_any(cfg: &AppConfig) -> Result<(), Denied> {
    agent_may_receive_any_as(cfg, None)
}

/// [`agent_may_receive_any`] for the destination `destination` ([`agent_may_receive_as`]).
pub fn agent_may_receive_any_as(cfg: &AppConfig, destination: Option<&str>) -> Result<(), Denied> {
    match agent_may_receive_as(cfg, destination, "image") {
        Ok(()) => Ok(()),
        Err(denied) => agent_may_receive_as(cfg, destination, "audio").map_err(|_| denied),
    }
}

/// The modalities an agent receives now — what [`agent_may_receive`] answers yes for.
pub fn agent_release(cfg: &AppConfig) -> Vec<Modality> {
    agent_release_as(cfg, None)
}

/// [`agent_release`] for the destination `destination` ([`agent_may_receive_as`]).
pub fn agent_release_as(cfg: &AppConfig, destination: Option<&str>) -> Vec<Modality> {
    [("image", Modality::Image), ("audio", Modality::Audio)]
        .into_iter()
        .filter(|(code, _)| agent_may_receive_as(cfg, destination, code).is_ok())
        .map(|(_, m)| m)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(images: bool, audio_setting_that_should_not_matter: bool) -> AppConfig {
        AppConfig {
            remote_image_bytes: images,
            mcp_bytes_enabled: audio_setting_that_should_not_matter,
            ..AppConfig::default()
        }
    }

    fn destination(
        name: &str,
        remote: bool,
        visual: bool,
        audio: bool,
    ) -> lodestash_protocol::dto::AgentDestination {
        lodestash_protocol::dto::AgentDestination {
            id: name.into(),
            name: name.into(),
            remote,
            visual_bytes: visual,
            audio_bytes: audio,
            carried_over: false,
            own_token: false,
        }
    }

    fn agents(on: bool, list: Vec<lodestash_protocol::dto::AgentDestination>) -> AppConfig {
        AppConfig {
            mcp_bytes_enabled: on,
            agent_destinations: Some(list),
            ..AppConfig::default()
        }
    }

    /// The gate answers on locality first, consent second — and never yes for audio.
    #[test]
    fn only_consented_images_leave_and_audio_never_does() {
        let off = cfg(false, false);
        let on = cfg(true, true);

        // This machine: no consent needed, for either modality.
        for endpoint in ["http://localhost:1234/v1", "http://127.0.0.1:11434"] {
            assert_eq!(may_send(&off, endpoint, Modality::Image), Ok(()));
            assert_eq!(may_send(&off, endpoint, Modality::Audio), Ok(()));
        }

        // A remote endpoint, however free, needs consent for images.
        let remote = "https://api.example.com/v1";
        assert!(matches!(
            may_send(&off, remote, Modality::Image),
            Err(Denied::NeedsConsent { .. })
        ));
        assert_eq!(may_send(&on, remote, Modality::Image), Ok(()));

        // Audio is refused with consent granted and byte release on: it is not a consent question.
        assert!(matches!(
            may_send(&on, remote, Modality::Audio),
            Err(Denied::AudioNeverLeaves { .. })
        ));

        // A host named to look local is remote (v1 plan S10).
        assert!(matches!(
            may_send(&off, "https://localhost.example.com/v1", Modality::Image),
            Err(Denied::NeedsConsent { .. })
        ));
    }

    /// Derived pixels answer for the asset they came from: a model's render is an image, a
    /// spectrogram is audio and stays here.
    #[test]
    fn derived_pixels_inherit_their_source_modality() {
        assert_eq!(Modality::of("model_3d"), Some(Modality::Image));
        assert_eq!(Modality::of("material"), Some(Modality::Image));
        assert_eq!(Modality::of("sprite"), Some(Modality::Image));
        assert_eq!(Modality::of("audio"), Some(Modality::Audio));
        assert_eq!(Modality::of("font"), None);
    }

    /// Metadata is not bytes: a new config releases nothing, the master switch alone releases
    /// nothing, and the cloud tagger's consent is not an agent's.
    #[test]
    fn a_new_config_releases_nothing_to_agents() {
        let new = AppConfig::default();
        assert!(matches!(
            agent_may_receive(&new, "texture"),
            Err(Denied::AgentBytesOff)
        ));
        assert!(matches!(
            agent_may_receive(&cfg(true, false), "texture"),
            Err(Denied::AgentBytesOff)
        ));
        assert!(matches!(
            agent_may_receive(&cfg(false, true), "texture"),
            Err(Denied::NoAgentDestination)
        ));
        assert!(agent_release(&cfg(false, true)).is_empty());
    }

    /// Consent is per modality, and the most restrictive destination answers: the engine cannot
    /// tell which destination is asking.
    /// ADR-0044: an agent its destination's own token identifies gets that destination's consent
    /// alone — sound for a local host even while another is marked remote, never sound for the
    /// remote one — and one nothing identifies still gets the intersection. A destination no
    /// longer listed has none; the master switch still wins.
    #[test]
    fn an_identified_destination_gets_its_own_consent() {
        let two = agents(
            true,
            vec![
                destination("codex", false, false, true),
                destination("cloud", true, true, false),
            ],
        );
        assert_eq!(agent_may_receive_as(&two, Some("codex"), "audio"), Ok(()));
        assert_eq!(
            agent_may_receive_as(&two, Some("codex"), "image"),
            Err(Denied::DestinationNeedsConsent {
                modality: Modality::Image
            })
        );
        assert_eq!(agent_may_receive_as(&two, Some("cloud"), "image"), Ok(()));
        assert_eq!(
            agent_may_receive_as(&two, Some("cloud"), "audio"),
            Err(Denied::AgentAudioToRemote)
        );
        assert_eq!(
            agent_may_receive_as(&two, Some("gone"), "image"),
            Err(Denied::NoAgentDestination)
        );
        assert_eq!(
            agent_may_receive(&two, "audio"),
            Err(Denied::AgentAudioToRemote)
        );
        assert_eq!(
            agent_may_receive(&two, "image"),
            Err(Denied::AgentNeedsConsent {
                modality: Modality::Image
            })
        );
        assert_eq!(agent_release_as(&two, Some("codex")), [Modality::Audio]);
        assert!(agent_release(&two).is_empty());
        assert_eq!(
            agent_may_receive_any_as(&two, Some("cloud")),
            Ok(()),
            "pictures"
        );
        let off = AppConfig {
            mcp_bytes_enabled: false,
            ..two
        };
        assert_eq!(
            agent_may_receive_as(&off, Some("codex"), "audio"),
            Err(Denied::AgentBytesOff)
        );
    }

    #[test]
    fn each_modality_needs_every_destinations_consent() {
        let visual_only = agents(true, vec![destination("codex", false, true, false)]);
        assert_eq!(agent_may_receive(&visual_only, "model_3d"), Ok(()));
        assert_eq!(agent_may_receive(&visual_only, "font"), Ok(()));
        assert_eq!(
            agent_may_receive(&visual_only, "audio"),
            Err(Denied::AgentNeedsConsent {
                modality: Modality::Audio
            })
        );
        let two = agents(
            true,
            vec![
                destination("codex", false, true, true),
                destination("claude", false, false, true),
            ],
        );
        assert_eq!(
            agent_may_receive(&two, "texture"),
            Err(Denied::AgentNeedsConsent {
                modality: Modality::Image
            }),
            "one destination without visual consent withholds pictures from every agent"
        );
        assert_eq!(agent_may_receive(&two, "audio"), Ok(()));
        assert_eq!(agent_release(&two), vec![Modality::Audio]);
        // Master off wins over every consent.
        let off = agents(false, vec![destination("codex", false, true, true)]);
        assert!(matches!(
            agent_may_receive(&off, "texture"),
            Err(Denied::AgentBytesOff)
        ));
        // A type no consent covers is never released.
        let all = agents(true, vec![destination("codex", false, true, true)]);
        assert!(matches!(
            agent_may_receive(&all, "prefab"),
            Err(Denied::AgentNoModality { .. })
        ));
    }

    /// A destination the person marks remote never gets audio — even one whose stored consent says
    /// yes (a hand-edited config) — and its mark withholds audio from every agent.
    #[test]
    fn a_remote_destination_never_gets_audio() {
        let remote = agents(true, vec![destination("cloud", true, true, true)]);
        assert_eq!(
            agent_may_receive(&remote, "audio"),
            Err(Denied::AgentAudioToRemote)
        );
        assert_eq!(agent_may_receive(&remote, "image"), Ok(()));
        let mixed = agents(
            true,
            vec![
                destination("codex", false, true, true),
                destination("cloud", true, true, false),
            ],
        );
        assert_eq!(
            agent_may_receive(&mixed, "audio"),
            Err(Denied::AgentAudioToRemote)
        );
        assert_eq!(Denied::AgentAudioToRemote.missing_consent(), "remote_audio");
    }

    /// A config saved before the destinations existed carries its one switch over: on, as visual
    /// and audio to one unnamed local destination flagged for review; off, as none.
    #[test]
    fn the_one_switch_carries_over() {
        let mut on = AppConfig {
            mcp_bytes_enabled: true,
            agent_destinations: None,
            ..AppConfig::default()
        };
        assert_eq!(agent_release(&on), vec![Modality::Image, Modality::Audio]);
        assert!(on.settle_agent_destinations());
        let list = on.agent_destinations.clone().unwrap();
        assert_eq!(list.len(), 1);
        assert!(list[0].carried_over && list[0].name.is_empty() && !list[0].remote);
        assert!(!on.settle_agent_destinations(), "decided once");

        let mut off = AppConfig {
            mcp_bytes_enabled: false,
            agent_destinations: None,
            ..AppConfig::default()
        };
        off.settle_agent_destinations();
        assert_eq!(off.agent_destinations, Some(Vec::new()));
    }
}
