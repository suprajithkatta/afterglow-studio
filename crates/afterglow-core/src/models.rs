use serde::{Deserialize, Deserializer, Serialize, Serializer};
use uuid::Uuid;

/// Serializes UUIDs as uppercase hyphenated strings to match Swift `JSONEncoder`,
/// and deserializes case-insensitively like Swift `JSONDecoder`.
mod swift_uuid {
    use super::*;

    pub fn serialize<S>(id: &Uuid, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut buf = [0u8; uuid::fmt::Hyphenated::LENGTH];
        let upper = id.hyphenated().encode_upper(&mut buf);
        serializer.serialize_str(upper)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Uuid, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = String::deserialize(deserializer)?;
        Uuid::parse_str(&raw).map_err(serde::de::Error::custom)
    }
}

/// Optional UUID helper matching Swift `JSONEncoder` / `JSONDecoder`.
mod swift_uuid_opt {
    use super::*;

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<Uuid>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let raw = Option::<String>::deserialize(deserializer)?;
        match raw {
            Some(s) => Uuid::parse_str(&s)
                .map(Some)
                .map_err(serde::de::Error::custom),
            None => Ok(None),
        }
    }
}

/// sRGB color representation matching `Color(hex:)` and `NSColor.hexString` in `Models.swift`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RgbColor {
    pub r: f64,
    pub g: f64,
    pub b: f64,
}

impl RgbColor {
    pub const FALLBACK_HEX: u64 = 0xF5F2E6;

    pub const fn new(r: f64, g: f64, b: f64) -> Self {
        Self { r, g, b }
    }

    /// Mirrors Swift `Color(hex:)`: parses raw hex digits without `#`; falls back to `0xF5F2E6`.
    pub fn from_hex(hex: &str) -> Self {
        let value = u64::from_str_radix(hex, 16).unwrap_or(Self::FALLBACK_HEX);
        Self {
            r: ((value >> 16) & 0xFF) as f64 / 255.0,
            g: ((value >> 8) & 0xFF) as f64 / 255.0,
            b: (value & 0xFF) as f64 / 255.0,
        }
    }

    /// Mirrors Swift `NSColor.hexString`: `Int(component * 255)` (truncates toward zero) uppercase `RRGGBB`.
    pub fn to_hex_string(self) -> String {
        let r = (self.r.clamp(0.0, 1.0) * 255.0) as u8;
        let g = (self.g.clamp(0.0, 1.0) * 255.0) as u8;
        let b = (self.b.clamp(0.0, 1.0) * 255.0) as u8;
        format!("{r:02X}{g:02X}{b:02X}")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StyleGroup {
    #[serde(rename = "Kinetic type")]
    Kinetic,
    #[serde(rename = "Motion scenes")]
    Motion,
    #[serde(rename = "Magnetic")]
    Magnetic,
    #[serde(rename = "Native scenes")]
    Native,
}

impl StyleGroup {
    pub const ALL: &'static [Self] = &[Self::Kinetic, Self::Motion, Self::Magnetic, Self::Native];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Kinetic => "Kinetic type",
            Self::Motion => "Motion scenes",
            Self::Magnetic => "Magnetic",
            Self::Native => "Native scenes",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum StyleID {
    #[serde(rename = "Ship")]
    Ship,
    #[serde(rename = "Fisheye")]
    Fisheye,
    #[serde(rename = "Visual")]
    Visual,
    #[serde(rename = "Fisheye Visual")]
    FisheyeVisual,
    #[serde(rename = "Wall")]
    Wall,
    #[serde(rename = "Butter")]
    Butter,
    #[serde(rename = "Slot Machine")]
    SlotMachine,
    #[serde(rename = "Silk")]
    Silk,
    #[serde(rename = "Codestyle")]
    Codestyle,
    #[serde(rename = "Codestyle Visual")]
    CodestyleVisual,
    #[serde(rename = "Branches")]
    Branches,
    #[serde(rename = "Web")]
    Web,
    #[serde(rename = "Constellation")]
    Constellation,
    #[serde(rename = "Record")]
    Record,
    #[serde(rename = "Magnetic Rose")]
    MagneticRose,
    #[serde(rename = "Native Design")]
    NativeDesign,
    #[serde(rename = "Native Design Money")]
    Money,
    #[serde(rename = "Native Design Map")]
    Map,
    #[serde(rename = "Native Design Notifications")]
    Notifications,
}

impl Default for StyleID {
    fn default() -> Self {
        Self::Ship
    }
}

impl StyleID {
    pub const ALL: &'static [Self] = &[
        Self::Ship,
        Self::Fisheye,
        Self::Visual,
        Self::FisheyeVisual,
        Self::Wall,
        Self::Butter,
        Self::SlotMachine,
        Self::Silk,
        Self::Codestyle,
        Self::CodestyleVisual,
        Self::Branches,
        Self::Web,
        Self::Constellation,
        Self::Record,
        Self::MagneticRose,
        Self::NativeDesign,
        Self::Money,
        Self::Map,
        Self::Notifications,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Ship => "Ship",
            Self::Fisheye => "Fisheye",
            Self::Visual => "Visual",
            Self::FisheyeVisual => "Fisheye Visual",
            Self::Wall => "Wall",
            Self::Butter => "Butter",
            Self::SlotMachine => "Slot Machine",
            Self::Silk => "Silk",
            Self::Codestyle => "Codestyle",
            Self::CodestyleVisual => "Codestyle Visual",
            Self::Branches => "Branches",
            Self::Web => "Web",
            Self::Constellation => "Constellation",
            Self::Record => "Record",
            Self::MagneticRose => "Magnetic Rose",
            Self::NativeDesign => "Native Design",
            Self::Money => "Native Design Money",
            Self::Map => "Native Design Map",
            Self::Notifications => "Native Design Notifications",
        }
    }

    pub const fn group(self) -> StyleGroup {
        match self {
            Self::Ship
            | Self::Fisheye
            | Self::Visual
            | Self::FisheyeVisual
            | Self::Wall
            | Self::Butter
            | Self::SlotMachine
            | Self::Silk => StyleGroup::Kinetic,
            Self::Codestyle
            | Self::CodestyleVisual
            | Self::Branches
            | Self::Web
            | Self::Constellation => StyleGroup::Motion,
            Self::Record | Self::MagneticRose => StyleGroup::Magnetic,
            Self::NativeDesign | Self::Money | Self::Map | Self::Notifications => {
                StyleGroup::Native
            }
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnimationEngineKind {
    #[serde(rename = "Motion 30")]
    Studio,
    #[serde(rename = "Presets")]
    Presets,
    #[serde(rename = "Kinetic")]
    Kinetic,
    #[serde(rename = "Flow")]
    Flow,
    #[serde(rename = "Cinema")]
    Cinema,
    #[serde(rename = "Float")]
    Float,
    #[serde(rename = "Pulse")]
    Pulse,
    #[serde(rename = "Minimal")]
    Minimal,
}

impl Default for AnimationEngineKind {
    fn default() -> Self {
        Self::Kinetic
    }
}

impl AnimationEngineKind {
    pub const ALL: &'static [Self] = &[
        Self::Studio,
        Self::Presets,
        Self::Kinetic,
        Self::Flow,
        Self::Cinema,
        Self::Float,
        Self::Pulse,
        Self::Minimal,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Studio => "Motion 30",
            Self::Presets => "Presets",
            Self::Kinetic => "Kinetic",
            Self::Flow => "Flow",
            Self::Cinema => "Cinema",
            Self::Float => "Float",
            Self::Pulse => "Pulse",
            Self::Minimal => "Minimal",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum LyricExperienceMode {
    #[serde(rename = "Engines")]
    Standard,
    #[serde(rename = "Kinetic Pro")]
    KineticTypography,
    #[serde(rename = "Notification Flow")]
    NotificationFlow,
}

impl Default for LyricExperienceMode {
    fn default() -> Self {
        Self::Standard
    }
}

impl LyricExperienceMode {
    pub const ALL: &'static [Self] = &[
        Self::Standard,
        Self::KineticTypography,
        Self::NotificationFlow,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Standard => "Engines",
            Self::KineticTypography => "Kinetic Pro",
            Self::NotificationFlow => "Notification Flow",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PresetCategory {
    #[serde(rename = "Kinetic")]
    Kinetic,
    #[serde(rename = "Cinematic")]
    Cinematic,
    #[serde(rename = "Experimental")]
    Experimental,
    #[serde(rename = "Musical")]
    Musical,
}

impl PresetCategory {
    pub const ALL: &'static [Self] = &[
        Self::Kinetic,
        Self::Cinematic,
        Self::Experimental,
        Self::Musical,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Kinetic => "Kinetic",
            Self::Cinematic => "Cinematic",
            Self::Experimental => "Experimental",
            Self::Musical => "Musical",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct AnimationPresetDescriptor {
    pub entry_duration: f64,
    pub exit_duration: f64,
    pub base_energy: f64,
    pub uses_canvas: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AnimationPresetID {
    #[serde(rename = "Word Slam")]
    WordSlam,
    #[serde(rename = "Elastic Pop")]
    ElasticPop,
    #[serde(rename = "Letter Cascade")]
    LetterCascade,
    #[serde(rename = "3D Flip")]
    Flip3D,
    #[serde(rename = "Kinetic Stack")]
    KineticStack,
    #[serde(rename = "Gravity Drop")]
    GravityDrop,
    #[serde(rename = "Cinematic Zoom")]
    CinematicZoom,
    #[serde(rename = "Blur Reveal")]
    BlurReveal,
    #[serde(rename = "Depth Parallax")]
    DepthParallax,
    #[serde(rename = "Spotlight Reveal")]
    SpotlightReveal,
    #[serde(rename = "Vertical Shutter")]
    VerticalShutter,
    #[serde(rename = "Particle Formation")]
    ParticleFormation,
    #[serde(rename = "Liquid Morph")]
    LiquidMorph,
    #[serde(rename = "Glitch Distortion")]
    GlitchDistortion,
    #[serde(rename = "Neon Flicker")]
    NeonFlicker,
    #[serde(rename = "Smoke & Embers")]
    SmokeAndEmbers,
    #[serde(rename = "Scramble Decode")]
    ScrambleDecode,
    #[serde(rename = "Wave Typography")]
    WaveTypography,
    #[serde(rename = "Radial Burst")]
    RadialBurst,
    #[serde(rename = "Typewriter Reveal")]
    TypewriterReveal,
    #[serde(rename = "Letter Squeeze")]
    LetterSqueeze,
    #[serde(rename = "Echo Trail")]
    EchoTrail,
}

impl Default for AnimationPresetID {
    fn default() -> Self {
        Self::WordSlam
    }
}

impl AnimationPresetID {
    pub const ALL: &'static [Self] = &[
        Self::WordSlam,
        Self::ElasticPop,
        Self::LetterCascade,
        Self::Flip3D,
        Self::KineticStack,
        Self::GravityDrop,
        Self::CinematicZoom,
        Self::BlurReveal,
        Self::DepthParallax,
        Self::SpotlightReveal,
        Self::VerticalShutter,
        Self::ParticleFormation,
        Self::LiquidMorph,
        Self::GlitchDistortion,
        Self::NeonFlicker,
        Self::SmokeAndEmbers,
        Self::ScrambleDecode,
        Self::WaveTypography,
        Self::RadialBurst,
        Self::TypewriterReveal,
        Self::LetterSqueeze,
        Self::EchoTrail,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::WordSlam => "Word Slam",
            Self::ElasticPop => "Elastic Pop",
            Self::LetterCascade => "Letter Cascade",
            Self::Flip3D => "3D Flip",
            Self::KineticStack => "Kinetic Stack",
            Self::GravityDrop => "Gravity Drop",
            Self::CinematicZoom => "Cinematic Zoom",
            Self::BlurReveal => "Blur Reveal",
            Self::DepthParallax => "Depth Parallax",
            Self::SpotlightReveal => "Spotlight Reveal",
            Self::VerticalShutter => "Vertical Shutter",
            Self::ParticleFormation => "Particle Formation",
            Self::LiquidMorph => "Liquid Morph",
            Self::GlitchDistortion => "Glitch Distortion",
            Self::NeonFlicker => "Neon Flicker",
            Self::SmokeAndEmbers => "Smoke & Embers",
            Self::ScrambleDecode => "Scramble Decode",
            Self::WaveTypography => "Wave Typography",
            Self::RadialBurst => "Radial Burst",
            Self::TypewriterReveal => "Typewriter Reveal",
            Self::LetterSqueeze => "Letter Squeeze",
            Self::EchoTrail => "Echo Trail",
        }
    }

    pub const fn category(self) -> PresetCategory {
        match self {
            Self::WordSlam
            | Self::ElasticPop
            | Self::LetterCascade
            | Self::Flip3D
            | Self::KineticStack
            | Self::GravityDrop => PresetCategory::Kinetic,
            Self::CinematicZoom
            | Self::BlurReveal
            | Self::DepthParallax
            | Self::SpotlightReveal
            | Self::VerticalShutter => PresetCategory::Cinematic,
            Self::ParticleFormation
            | Self::LiquidMorph
            | Self::GlitchDistortion
            | Self::NeonFlicker
            | Self::SmokeAndEmbers
            | Self::ScrambleDecode => PresetCategory::Experimental,
            Self::WaveTypography
            | Self::RadialBurst
            | Self::TypewriterReveal
            | Self::LetterSqueeze
            | Self::EchoTrail => PresetCategory::Musical,
        }
    }

    pub const fn descriptor(self) -> AnimationPresetDescriptor {
        match self {
            Self::WordSlam => AnimationPresetDescriptor {
                entry_duration: 0.28,
                exit_duration: 0.26,
                base_energy: 1.0,
                uses_canvas: true,
            },
            Self::ElasticPop => AnimationPresetDescriptor {
                entry_duration: 0.42,
                exit_duration: 0.26,
                base_energy: 0.88,
                uses_canvas: true,
            },
            Self::LetterCascade => AnimationPresetDescriptor {
                entry_duration: 0.36,
                exit_duration: 0.26,
                base_energy: 0.72,
                uses_canvas: false,
            },
            Self::Flip3D => AnimationPresetDescriptor {
                entry_duration: 0.44,
                exit_duration: 0.30,
                base_energy: 0.82,
                uses_canvas: false,
            },
            Self::KineticStack => AnimationPresetDescriptor {
                entry_duration: 0.34,
                exit_duration: 0.30,
                base_energy: 0.90,
                uses_canvas: false,
            },
            Self::GravityDrop => AnimationPresetDescriptor {
                entry_duration: 0.50,
                exit_duration: 0.28,
                base_energy: 0.86,
                uses_canvas: true,
            },
            Self::CinematicZoom => AnimationPresetDescriptor {
                entry_duration: 0.58,
                exit_duration: 0.44,
                base_energy: 0.65,
                uses_canvas: false,
            },
            Self::BlurReveal => AnimationPresetDescriptor {
                entry_duration: 0.52,
                exit_duration: 0.38,
                base_energy: 0.52,
                uses_canvas: false,
            },
            Self::DepthParallax => AnimationPresetDescriptor {
                entry_duration: 0.46,
                exit_duration: 0.36,
                base_energy: 0.60,
                uses_canvas: false,
            },
            Self::SpotlightReveal => AnimationPresetDescriptor {
                entry_duration: 0.44,
                exit_duration: 0.34,
                base_energy: 0.76,
                uses_canvas: true,
            },
            Self::VerticalShutter => AnimationPresetDescriptor {
                entry_duration: 0.40,
                exit_duration: 0.32,
                base_energy: 0.78,
                uses_canvas: false,
            },
            Self::ParticleFormation => AnimationPresetDescriptor {
                entry_duration: 0.54,
                exit_duration: 0.38,
                base_energy: 0.92,
                uses_canvas: true,
            },
            Self::LiquidMorph => AnimationPresetDescriptor {
                entry_duration: 0.48,
                exit_duration: 0.36,
                base_energy: 0.68,
                uses_canvas: true,
            },
            Self::GlitchDistortion => AnimationPresetDescriptor {
                entry_duration: 0.28,
                exit_duration: 0.22,
                base_energy: 0.95,
                uses_canvas: true,
            },
            Self::NeonFlicker => AnimationPresetDescriptor {
                entry_duration: 0.42,
                exit_duration: 0.30,
                base_energy: 0.84,
                uses_canvas: false,
            },
            Self::SmokeAndEmbers => AnimationPresetDescriptor {
                entry_duration: 0.56,
                exit_duration: 0.44,
                base_energy: 0.74,
                uses_canvas: true,
            },
            Self::ScrambleDecode => AnimationPresetDescriptor {
                entry_duration: 0.46,
                exit_duration: 0.26,
                base_energy: 0.76,
                uses_canvas: false,
            },
            Self::WaveTypography => AnimationPresetDescriptor {
                entry_duration: 0.40,
                exit_duration: 0.30,
                base_energy: 0.74,
                uses_canvas: true,
            },
            Self::RadialBurst => AnimationPresetDescriptor {
                entry_duration: 0.36,
                exit_duration: 0.30,
                base_energy: 0.96,
                uses_canvas: true,
            },
            Self::TypewriterReveal => AnimationPresetDescriptor {
                entry_duration: 0.48,
                exit_duration: 0.24,
                base_energy: 0.60,
                uses_canvas: false,
            },
            Self::LetterSqueeze => AnimationPresetDescriptor {
                entry_duration: 0.44,
                exit_duration: 0.30,
                base_energy: 0.72,
                uses_canvas: false,
            },
            Self::EchoTrail => AnimationPresetDescriptor {
                entry_duration: 0.42,
                exit_duration: 0.34,
                base_energy: 0.78,
                uses_canvas: false,
            },
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MotionSystemCategory {
    #[serde(rename = "Experimental Type")]
    ExperimentalType,
    #[serde(rename = "Cinematic Type")]
    CinematicType,
    #[serde(rename = "Destruction")]
    Destruction,
    #[serde(rename = "Generative")]
    Generative,
    #[serde(rename = "Editorial")]
    Editorial,
    #[serde(rename = "Immersive")]
    Immersive,
}

impl MotionSystemCategory {
    pub const ALL: &'static [Self] = &[
        Self::ExperimentalType,
        Self::CinematicType,
        Self::Destruction,
        Self::Generative,
        Self::Editorial,
        Self::Immersive,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::ExperimentalType => "Experimental Type",
            Self::CinematicType => "Cinematic Type",
            Self::Destruction => "Destruction",
            Self::Generative => "Generative",
            Self::Editorial => "Editorial",
            Self::Immersive => "Immersive",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MotionSystemID {
    #[serde(rename = "Liquid Typography")]
    LiquidTypography,
    #[serde(rename = "Elastic Typography")]
    ElasticTypography,
    #[serde(rename = "Typography Morph")]
    TypographyMorph,
    #[serde(rename = "3D Perspective Typography")]
    Perspective3DTypography,
    #[serde(rename = "Wave Typography")]
    WaveTypography,
    #[serde(rename = "Cinematic Reveal")]
    CinematicReveal,
    #[serde(rename = "Shutter Typography")]
    ShutterTypography,
    #[serde(rename = "Depth Explosion")]
    DepthExplosion,
    #[serde(rename = "Volumetric Light Sweep")]
    VolumetricLightSweep,
    #[serde(rename = "Film Grain Typography")]
    FilmGrainTypography,
    #[serde(rename = "Shatter Typography")]
    ShatterTypography,
    #[serde(rename = "Digital Glitch")]
    DigitalGlitch,
    #[serde(rename = "Particle Dissolve")]
    ParticleDissolve,
    #[serde(rename = "Pixel Sorting")]
    PixelSorting,
    #[serde(rename = "Typography Explosion")]
    TypographyExplosion,
    #[serde(rename = "Particle Constellation")]
    ParticleConstellation,
    #[serde(rename = "Fluid Simulation")]
    FluidSimulation,
    #[serde(rename = "Procedural Geometry Tunnel")]
    ProceduralGeometryTunnel,
    #[serde(rename = "Recursive Typography")]
    RecursiveTypography,
    #[serde(rename = "3D Waveform Architecture")]
    Waveform3DArchitecture,
    #[serde(rename = "Swiss Grid Typography")]
    SwissGridTypography,
    #[serde(rename = "Brutalist Typography")]
    BrutalistTypography,
    #[serde(rename = "Split-Screen Typography")]
    SplitScreenTypography,
    #[serde(rename = "Typography Collage")]
    TypographyCollage,
    #[serde(rename = "Newspaper Motion")]
    NewspaperMotion,
    #[serde(rename = "Anamorphic Typography")]
    AnamorphicTypography,
    #[serde(rename = "Slit-Scan Typography")]
    SlitScanTypography,
    #[serde(rename = "Holographic Typography")]
    HolographicTypography,
    #[serde(rename = "Infinite Typography")]
    InfiniteTypography,
    #[serde(rename = "Liquid Chrome")]
    LiquidChrome,
}

impl Default for MotionSystemID {
    fn default() -> Self {
        Self::Perspective3DTypography
    }
}

impl MotionSystemID {
    pub const ALL: &'static [Self] = &[
        Self::LiquidTypography,
        Self::ElasticTypography,
        Self::TypographyMorph,
        Self::Perspective3DTypography,
        Self::WaveTypography,
        Self::CinematicReveal,
        Self::ShutterTypography,
        Self::DepthExplosion,
        Self::VolumetricLightSweep,
        Self::FilmGrainTypography,
        Self::ShatterTypography,
        Self::DigitalGlitch,
        Self::ParticleDissolve,
        Self::PixelSorting,
        Self::TypographyExplosion,
        Self::ParticleConstellation,
        Self::FluidSimulation,
        Self::ProceduralGeometryTunnel,
        Self::RecursiveTypography,
        Self::Waveform3DArchitecture,
        Self::SwissGridTypography,
        Self::BrutalistTypography,
        Self::SplitScreenTypography,
        Self::TypographyCollage,
        Self::NewspaperMotion,
        Self::AnamorphicTypography,
        Self::SlitScanTypography,
        Self::HolographicTypography,
        Self::InfiniteTypography,
        Self::LiquidChrome,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::LiquidTypography => "Liquid Typography",
            Self::ElasticTypography => "Elastic Typography",
            Self::TypographyMorph => "Typography Morph",
            Self::Perspective3DTypography => "3D Perspective Typography",
            Self::WaveTypography => "Wave Typography",
            Self::CinematicReveal => "Cinematic Reveal",
            Self::ShutterTypography => "Shutter Typography",
            Self::DepthExplosion => "Depth Explosion",
            Self::VolumetricLightSweep => "Volumetric Light Sweep",
            Self::FilmGrainTypography => "Film Grain Typography",
            Self::ShatterTypography => "Shatter Typography",
            Self::DigitalGlitch => "Digital Glitch",
            Self::ParticleDissolve => "Particle Dissolve",
            Self::PixelSorting => "Pixel Sorting",
            Self::TypographyExplosion => "Typography Explosion",
            Self::ParticleConstellation => "Particle Constellation",
            Self::FluidSimulation => "Fluid Simulation",
            Self::ProceduralGeometryTunnel => "Procedural Geometry Tunnel",
            Self::RecursiveTypography => "Recursive Typography",
            Self::Waveform3DArchitecture => "3D Waveform Architecture",
            Self::SwissGridTypography => "Swiss Grid Typography",
            Self::BrutalistTypography => "Brutalist Typography",
            Self::SplitScreenTypography => "Split-Screen Typography",
            Self::TypographyCollage => "Typography Collage",
            Self::NewspaperMotion => "Newspaper Motion",
            Self::AnamorphicTypography => "Anamorphic Typography",
            Self::SlitScanTypography => "Slit-Scan Typography",
            Self::HolographicTypography => "Holographic Typography",
            Self::InfiniteTypography => "Infinite Typography",
            Self::LiquidChrome => "Liquid Chrome",
        }
    }

    pub const fn category(self) -> MotionSystemCategory {
        match self {
            Self::LiquidTypography
            | Self::ElasticTypography
            | Self::TypographyMorph
            | Self::Perspective3DTypography
            | Self::WaveTypography => MotionSystemCategory::ExperimentalType,
            Self::CinematicReveal
            | Self::ShutterTypography
            | Self::DepthExplosion
            | Self::VolumetricLightSweep
            | Self::FilmGrainTypography => MotionSystemCategory::CinematicType,
            Self::ShatterTypography
            | Self::DigitalGlitch
            | Self::ParticleDissolve
            | Self::PixelSorting
            | Self::TypographyExplosion => MotionSystemCategory::Destruction,
            Self::ParticleConstellation
            | Self::FluidSimulation
            | Self::ProceduralGeometryTunnel
            | Self::RecursiveTypography
            | Self::Waveform3DArchitecture => MotionSystemCategory::Generative,
            Self::SwissGridTypography
            | Self::BrutalistTypography
            | Self::SplitScreenTypography
            | Self::TypographyCollage
            | Self::NewspaperMotion => MotionSystemCategory::Editorial,
            Self::AnamorphicTypography
            | Self::SlitScanTypography
            | Self::HolographicTypography
            | Self::InfiniteTypography
            | Self::LiquidChrome => MotionSystemCategory::Immersive,
        }
    }

    pub const fn uses_metal_shader(self) -> bool {
        matches!(
            self,
            Self::FluidSimulation
                | Self::LiquidChrome
                | Self::VolumetricLightSweep
                | Self::ProceduralGeometryTunnel
                | Self::HolographicTypography
                | Self::SlitScanTypography
                | Self::PixelSorting
                | Self::DigitalGlitch
        )
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KineticFontWeightChoice {
    #[serde(rename = "Regular")]
    Regular,
    #[serde(rename = "Medium")]
    Medium,
    #[serde(rename = "Semibold")]
    Semibold,
    #[serde(rename = "Bold")]
    Bold,
    #[serde(rename = "Heavy")]
    Heavy,
    #[serde(rename = "Black")]
    Black,
}

impl Default for KineticFontWeightChoice {
    fn default() -> Self {
        Self::Bold
    }
}

impl KineticFontWeightChoice {
    pub const ALL: &'static [Self] = &[
        Self::Regular,
        Self::Medium,
        Self::Semibold,
        Self::Bold,
        Self::Heavy,
        Self::Black,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Regular => "Regular",
            Self::Medium => "Medium",
            Self::Semibold => "Semibold",
            Self::Bold => "Bold",
            Self::Heavy => "Heavy",
            Self::Black => "Black",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum KineticTypographyPresetID {
    #[serde(rename = "Cinematic Reveal")]
    CinematicReveal,
    #[serde(rename = "Blur Emergence")]
    BlurEmergence,
    #[serde(rename = "Kinetic Flow")]
    KineticFlow,
    #[serde(rename = "Word Explosion")]
    WordExplosion,
    #[serde(rename = "Liquid Typography")]
    LiquidTypography,
    #[serde(rename = "Elastic Letters")]
    ElasticLetters,
    #[serde(rename = "Neon Pulse")]
    NeonPulse,
    #[serde(rename = "Typewriter Pro")]
    TypewriterPro,
    #[serde(rename = "Floating Words")]
    FloatingWords,
    #[serde(rename = "Particle Typography")]
    ParticleTypography,
    #[serde(rename = "Wave Typography")]
    WaveTypography,
    #[serde(rename = "Glitch Reveal")]
    GlitchReveal,
    #[serde(rename = "Magnetic Words")]
    MagneticWords,
    #[serde(rename = "Rotating Characters")]
    RotatingCharacters,
    #[serde(rename = "Depth Typography")]
    DepthTypography,
    #[serde(rename = "Smoke Reveal")]
    SmokeReveal,
    #[serde(rename = "Light Sweep")]
    LightSweep,
    #[serde(rename = "Chromatic Motion")]
    ChromaticMotion,
    #[serde(rename = "Frequency Typography")]
    FrequencyTypography,
    #[serde(rename = "Dynamic Chorus")]
    DynamicChorus,
}

impl Default for KineticTypographyPresetID {
    fn default() -> Self {
        Self::BlurEmergence
    }
}

impl KineticTypographyPresetID {
    pub const ALL: &'static [Self] = &[
        Self::CinematicReveal,
        Self::BlurEmergence,
        Self::KineticFlow,
        Self::WordExplosion,
        Self::LiquidTypography,
        Self::ElasticLetters,
        Self::NeonPulse,
        Self::TypewriterPro,
        Self::FloatingWords,
        Self::ParticleTypography,
        Self::WaveTypography,
        Self::GlitchReveal,
        Self::MagneticWords,
        Self::RotatingCharacters,
        Self::DepthTypography,
        Self::SmokeReveal,
        Self::LightSweep,
        Self::ChromaticMotion,
        Self::FrequencyTypography,
        Self::DynamicChorus,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::CinematicReveal => "Cinematic Reveal",
            Self::BlurEmergence => "Blur Emergence",
            Self::KineticFlow => "Kinetic Flow",
            Self::WordExplosion => "Word Explosion",
            Self::LiquidTypography => "Liquid Typography",
            Self::ElasticLetters => "Elastic Letters",
            Self::NeonPulse => "Neon Pulse",
            Self::TypewriterPro => "Typewriter Pro",
            Self::FloatingWords => "Floating Words",
            Self::ParticleTypography => "Particle Typography",
            Self::WaveTypography => "Wave Typography",
            Self::GlitchReveal => "Glitch Reveal",
            Self::MagneticWords => "Magnetic Words",
            Self::RotatingCharacters => "Rotating Characters",
            Self::DepthTypography => "Depth Typography",
            Self::SmokeReveal => "Smoke Reveal",
            Self::LightSweep => "Light Sweep",
            Self::ChromaticMotion => "Chromatic Motion",
            Self::FrequencyTypography => "Frequency Typography",
            Self::DynamicChorus => "Dynamic Chorus",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MotionMaterialID {
    #[serde(rename = "Auto")]
    Auto,
    #[serde(rename = "Liquid Glass")]
    LiquidGlass,
    #[serde(rename = "Chrome")]
    Chrome,
    #[serde(rename = "Holographic")]
    Holographic,
    #[serde(rename = "Metallic")]
    Metallic,
    #[serde(rename = "Matte")]
    Matte,
    #[serde(rename = "Neon")]
    Neon,
    #[serde(rename = "Frosted Glass")]
    FrostedGlass,
    #[serde(rename = "Iridescent")]
    Iridescent,
    #[serde(rename = "Emissive")]
    Emissive,
}

impl Default for MotionMaterialID {
    fn default() -> Self {
        Self::Auto
    }
}

impl MotionMaterialID {
    pub const ALL: &'static [Self] = &[
        Self::Auto,
        Self::LiquidGlass,
        Self::Chrome,
        Self::Holographic,
        Self::Metallic,
        Self::Matte,
        Self::Neon,
        Self::FrostedGlass,
        Self::Iridescent,
        Self::Emissive,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::LiquidGlass => "Liquid Glass",
            Self::Chrome => "Chrome",
            Self::Holographic => "Holographic",
            Self::Metallic => "Metallic",
            Self::Matte => "Matte",
            Self::Neon => "Neon",
            Self::FrostedGlass => "Frosted Glass",
            Self::Iridescent => "Iridescent",
            Self::Emissive => "Emissive",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum MotionCameraMode {
    #[serde(rename = "Auto")]
    Auto,
    #[serde(rename = "Locked")]
    Locked,
    #[serde(rename = "Slow Drift")]
    Drift,
    #[serde(rename = "Dolly In")]
    DollyIn,
    #[serde(rename = "3D Orbit")]
    Orbit,
    #[serde(rename = "Tracking")]
    Tracking,
    #[serde(rename = "Handheld")]
    Handheld,
}

impl Default for MotionCameraMode {
    fn default() -> Self {
        Self::Auto
    }
}

impl MotionCameraMode {
    pub const ALL: &'static [Self] = &[
        Self::Auto,
        Self::Locked,
        Self::Drift,
        Self::DollyIn,
        Self::Orbit,
        Self::Tracking,
        Self::Handheld,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Locked => "Locked",
            Self::Drift => "Slow Drift",
            Self::DollyIn => "Dolly In",
            Self::Orbit => "3D Orbit",
            Self::Tracking => "Tracking",
            Self::Handheld => "Handheld",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum CompositionMode {
    #[serde(rename = "Immersive")]
    Immersive,
    #[serde(rename = "Spatial")]
    Spatial,
    #[serde(rename = "Editorial")]
    Editorial,
    #[serde(rename = "Atmospheric")]
    Atmospheric,
    #[serde(rename = "Experimental")]
    Experimental,
}

impl Default for CompositionMode {
    fn default() -> Self {
        Self::Immersive
    }
}

impl CompositionMode {
    pub const ALL: &'static [Self] = &[
        Self::Immersive,
        Self::Spatial,
        Self::Editorial,
        Self::Atmospheric,
        Self::Experimental,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Immersive => "Immersive",
            Self::Spatial => "Spatial",
            Self::Editorial => "Editorial",
            Self::Atmospheric => "Atmospheric",
            Self::Experimental => "Experimental",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ArtDirectionProfile {
    #[serde(rename = "Auto")]
    Auto,
    #[serde(rename = "Rock")]
    Rock,
    #[serde(rename = "Romantic")]
    Romantic,
    #[serde(rename = "Electronic")]
    Electronic,
    #[serde(rename = "Hip-Hop")]
    HipHop,
    #[serde(rename = "Classical")]
    Classical,
    #[serde(rename = "Ambient")]
    Ambient,
    #[serde(rename = "Metal")]
    Metal,
    #[serde(rename = "Indie")]
    Indie,
}

impl Default for ArtDirectionProfile {
    fn default() -> Self {
        Self::Auto
    }
}

impl ArtDirectionProfile {
    pub const ALL: &'static [Self] = &[
        Self::Auto,
        Self::Rock,
        Self::Romantic,
        Self::Electronic,
        Self::HipHop,
        Self::Classical,
        Self::Ambient,
        Self::Metal,
        Self::Indie,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Auto => "Auto",
            Self::Rock => "Rock",
            Self::Romantic => "Romantic",
            Self::Electronic => "Electronic",
            Self::HipHop => "Hip-Hop",
            Self::Classical => "Classical",
            Self::Ambient => "Ambient",
            Self::Metal => "Metal",
            Self::Indie => "Indie",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum AppThemeID {
    #[serde(rename = "Warm Paper")]
    WarmPaper,
    #[serde(rename = "Midnight")]
    Midnight,
    #[serde(rename = "Slate Studio")]
    Slate,
    #[serde(rename = "Nordic Mist")]
    Nordic,
    #[serde(rename = "Sunset Ember")]
    Ember,
    #[serde(rename = "Match Artwork")]
    Artwork,
}

impl Default for AppThemeID {
    fn default() -> Self {
        Self::WarmPaper
    }
}

impl AppThemeID {
    pub const ALL: &'static [Self] = &[
        Self::WarmPaper,
        Self::Midnight,
        Self::Slate,
        Self::Nordic,
        Self::Ember,
        Self::Artwork,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::WarmPaper => "Warm Paper",
            Self::Midnight => "Midnight",
            Self::Slate => "Slate Studio",
            Self::Nordic => "Nordic Mist",
            Self::Ember => "Sunset Ember",
            Self::Artwork => "Match Artwork",
        }
    }

    pub const fn is_dark(self) -> bool {
        match self {
            Self::WarmPaper | Self::Nordic => false,
            Self::Midnight | Self::Slate | Self::Ember | Self::Artwork => true,
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum NotificationBackgroundStyle {
    #[serde(rename = "Ambient Violet")]
    AmbientViolet,
    #[serde(rename = "Artwork Glow")]
    ArtworkGlow,
    #[serde(rename = "Original Artwork")]
    OriginalArtwork,
}

impl Default for NotificationBackgroundStyle {
    fn default() -> Self {
        Self::AmbientViolet
    }
}

impl NotificationBackgroundStyle {
    pub const ALL: &'static [Self] = &[
        Self::AmbientViolet,
        Self::ArtworkGlow,
        Self::OriginalArtwork,
    ];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::AmbientViolet => "Ambient Violet",
            Self::ArtworkGlow => "Artwork Glow",
            Self::OriginalArtwork => "Original Artwork",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackgroundPosition {
    #[serde(rename = "Center")]
    Center,
    #[serde(rename = "Top")]
    Top,
    #[serde(rename = "Bottom")]
    Bottom,
}

impl Default for BackgroundPosition {
    fn default() -> Self {
        Self::Center
    }
}

impl BackgroundPosition {
    pub const ALL: &'static [Self] = &[Self::Center, Self::Top, Self::Bottom];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Center => "Center",
            Self::Top => "Top",
            Self::Bottom => "Bottom",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackgroundMotionMode {
    #[serde(rename = "Static")]
    StaticImage,
    #[serde(rename = "Subtle Movement")]
    SubtleMovement,
}

impl Default for BackgroundMotionMode {
    fn default() -> Self {
        Self::SubtleMovement
    }
}

impl BackgroundMotionMode {
    pub const ALL: &'static [Self] = &[Self::StaticImage, Self::SubtleMovement];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::StaticImage => "Static",
            Self::SubtleMovement => "Subtle Movement",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum BackgroundSourceMode {
    #[serde(rename = "Original Image")]
    OriginalImage,
    #[serde(rename = "Color Theme")]
    ThemeColors,
}

impl Default for BackgroundSourceMode {
    fn default() -> Self {
        Self::OriginalImage
    }
}

impl BackgroundSourceMode {
    pub const ALL: &'static [Self] = &[Self::OriginalImage, Self::ThemeColors];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::OriginalImage => "Original Image",
            Self::ThemeColors => "Color Theme",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PlayerChoice {
    #[serde(rename = "Automatic")]
    Automatic,
    #[serde(rename = "Music")]
    Music,
    #[serde(rename = "Spotify")]
    Spotify,
}

impl Default for PlayerChoice {
    fn default() -> Self {
        Self::Automatic
    }
}

impl PlayerChoice {
    pub const ALL: &'static [Self] = &[Self::Automatic, Self::Music, Self::Spotify];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Automatic => "Automatic",
            Self::Music => "Music",
            Self::Spotify => "Spotify",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|v| v.raw_value() == raw)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum OverlayPlacement {
    #[serde(rename = "Top")]
    Top,
    #[serde(rename = "Center")]
    Center,
    #[serde(rename = "Bottom")]
    Bottom,
}

impl Default for OverlayPlacement {
    fn default() -> Self {
        Self::Bottom
    }
}

impl OverlayPlacement {
    pub const ALL: &'static [Self] = &[Self::Top, Self::Center, Self::Bottom];

    pub const fn raw_value(self) -> &'static str {
        match self {
            Self::Top => "Top",
            Self::Center => "Center",
            Self::Bottom => "Bottom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LyricTiming {
    Word,
    Line,
    Plain,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricWord {
    #[serde(with = "swift_uuid")]
    pub id: Uuid,
    pub text: String,
    pub start: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<f64>,
}

impl LyricWord {
    pub fn new(text: impl Into<String>, start: f64, end: Option<f64>) -> Self {
        Self {
            id: Uuid::new_v4(),
            text: text.into(),
            start,
            end,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct LyricLine {
    #[serde(with = "swift_uuid")]
    pub id: Uuid,
    pub start: f64,
    pub text: String,
    pub words: Vec<LyricWord>,
}

impl LyricLine {
    pub fn new(start: f64, text: impl Into<String>, words: Vec<LyricWord>) -> Self {
        Self {
            id: Uuid::new_v4(),
            start,
            text: text.into(),
            words,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LyricDocument {
    #[serde(with = "swift_uuid")]
    pub id: Uuid,
    pub title: String,
    pub artist: String,
    pub source_name: String,
    pub lines: Vec<LyricLine>,
    pub timing: LyricTiming,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub album: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub duration: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_identifier: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub isrc: Option<String>,
}

impl<'de> Deserialize<'de> for LyricDocument {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawLyricDocument {
            #[serde(default, with = "swift_uuid_opt")]
            id: Option<Uuid>,
            title: String,
            artist: String,
            source_name: String,
            lines: Vec<LyricLine>,
            #[serde(default)]
            timing: Option<LyricTiming>,
            #[serde(default)]
            album: Option<String>,
            #[serde(default)]
            duration: Option<f64>,
            #[serde(default)]
            track_identifier: Option<String>,
            #[serde(default)]
            isrc: Option<String>,
        }

        let raw = RawLyricDocument::deserialize(deserializer)?;
        let timing = raw.timing.unwrap_or_else(|| {
            if raw.lines.iter().any(|line| !line.words.is_empty()) {
                LyricTiming::Word
            } else {
                LyricTiming::Line
            }
        });

        Ok(Self {
            id: raw.id.unwrap_or_else(Uuid::new_v4),
            title: raw.title,
            artist: raw.artist,
            source_name: raw.source_name,
            lines: raw.lines,
            timing,
            album: raw.album,
            duration: raw.duration,
            track_identifier: raw.track_identifier,
            isrc: raw.isrc,
        })
    }
}

impl LyricDocument {
    /// Binary-search lookup matching Swift `LyricDocument.line(at:)`.
    pub fn line_at(&self, time: f64) -> Option<(usize, &LyricLine)> {
        if self.lines.is_empty() {
            return None;
        }
        let mut low = 0usize;
        let mut high = self.lines.len();
        while low < high {
            let mid = (low + high) / 2;
            if self.lines[mid].start <= time {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        let index = low.saturating_sub(1);
        if self.lines[index].start <= time {
            Some((index, &self.lines[index]))
        } else {
            None
        }
    }

    /// Exports LRC text matching Swift `LyricDocument.exportLRC()`.
    pub fn export_lrc(&self) -> String {
        self.lines
            .iter()
            .map(|line| {
                if self.timing == LyricTiming::Plain {
                    return line.text.clone();
                }
                let total_ms = (line.start.max(0.0) * 1000.0).round() as u64;
                let m = total_ms / 60_000;
                let s = (total_ms % 60_000) / 1_000;
                let cs = (total_ms % 1_000) / 10;
                if !line.words.is_empty() {
                    let word_text = line
                        .words
                        .iter()
                        .map(|w| {
                            let wm = (w.start.max(0.0) * 1000.0).round() as u64;
                            format!(
                                "<{:02}:{:02}.{:02}>{}",
                                wm / 60_000,
                                (wm % 60_000) / 1_000,
                                (wm % 1_000) / 10,
                                w.text
                            )
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    format!("[{m:02}:{s:02}.{cs:02}]{word_text}")
                } else {
                    format!("[{m:02}:{s:02}.{cs:02}]{}", line.text)
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }
}
