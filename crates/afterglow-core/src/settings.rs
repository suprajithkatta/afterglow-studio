use std::collections::{HashMap, HashSet};
use std::hash::Hash;

use serde::{Deserialize, Serialize};

use crate::models::{
    AnimationEngineKind, AnimationPresetID, AppThemeID, ArtDirectionProfile, BackgroundMotionMode,
    BackgroundPosition, BackgroundSourceMode, CompositionMode, KineticFontWeightChoice,
    KineticTypographyPresetID, LyricExperienceMode, MotionCameraMode, MotionMaterialID,
    MotionSystemID, NotificationBackgroundStyle, OverlayPlacement, PlayerChoice, RgbColor, StyleID,
};

pub const DEFAULT_FONT_FAMILY: &str = "SF Pro Rounded";
pub const DEFAULT_TEXT_COLOR_HEX: &str = "F4F2E5";
pub const DEFAULT_ACCENT_COLOR_HEX: &str = "BAF26B";
pub const DEFAULT_SECONDARY_COLOR_HEX: &str = "99A0AA";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KineticTypographySettings {
    pub active_preset: KineticTypographyPresetID,
    pub font_family: String,
    pub font_size_scale: f64,
    pub font_weight: KineticFontWeightChoice,
    pub letter_spacing: f64,
    pub word_spacing: f64,
    pub animation_speed: f64,
    pub blur_intensity: f64,
    pub glow_intensity: f64,
    pub animation_duration: f64,
    pub background_opacity: f64,
    pub word_highlight_enabled: bool,
    pub audio_reactivity: f64,
}

impl Default for KineticTypographySettings {
    fn default() -> Self {
        Self {
            active_preset: KineticTypographyPresetID::BlurEmergence,
            font_family: DEFAULT_FONT_FAMILY.to_string(),
            font_size_scale: 1.0,
            font_weight: KineticFontWeightChoice::Bold,
            letter_spacing: 0.0,
            word_spacing: 0.28,
            animation_speed: 1.0,
            blur_intensity: 1.0,
            glow_intensity: 0.75,
            animation_duration: 0.48,
            background_opacity: 1.0,
            word_highlight_enabled: true,
            audio_reactivity: 0.85,
        }
    }
}

impl KineticTypographySettings {
    pub fn clamped_speed(&self) -> f64 {
        self.animation_speed.clamp(0.35, 2.2)
    }

    pub fn clamped_duration(&self) -> f64 {
        self.animation_duration.clamp(0.16, 1.4)
    }

    pub fn clamped_blur(&self) -> f64 {
        self.blur_intensity.clamp(0.0, 2.5)
    }

    pub fn clamped_glow(&self) -> f64 {
        self.glow_intensity.clamp(0.0, 2.0)
    }

    pub fn clamped_audio(&self) -> f64 {
        self.audio_reactivity.clamp(0.0, 2.0)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NotificationFlowSettings {
    pub card_width_scale: f64,
    pub card_height_scale: f64,
    pub corner_radius: f64,
    pub card_spacing: f64,
    pub visible_cards: i32,
    pub glass_transparency: f64,
    pub background_blur: f64,
    pub border_intensity: f64,
    pub glow_intensity: f64,
    pub animation_speed: f64,
    pub typography_scale: f64,
    pub font_family: String,
    pub background_style: NotificationBackgroundStyle,
    pub audio_reactivity: f64,
}

impl Default for NotificationFlowSettings {
    fn default() -> Self {
        Self {
            card_width_scale: 0.72,
            card_height_scale: 1.0,
            corner_radius: 28.0,
            card_spacing: 22.0,
            visible_cards: 3,
            glass_transparency: 0.20,
            background_blur: 18.0,
            border_intensity: 0.52,
            glow_intensity: 0.65,
            animation_speed: 1.0,
            typography_scale: 1.0,
            font_family: DEFAULT_FONT_FAMILY.to_string(),
            background_style: NotificationBackgroundStyle::AmbientViolet,
            audio_reactivity: 0.75,
        }
    }
}

impl NotificationFlowSettings {
    pub fn clamped_width(&self) -> f64 {
        self.card_width_scale.clamp(0.45, 0.94)
    }

    pub fn clamped_height(&self) -> f64 {
        self.card_height_scale.clamp(0.70, 1.45)
    }

    pub fn clamped_radius(&self) -> f64 {
        self.corner_radius.clamp(12.0, 44.0)
    }

    pub fn clamped_spacing(&self) -> f64 {
        self.card_spacing.clamp(8.0, 48.0)
    }

    pub fn clamped_visible(&self) -> i32 {
        if self.visible_cards >= 5 {
            5
        } else {
            3
        }
    }

    pub fn clamped_transparency(&self) -> f64 {
        self.glass_transparency.clamp(0.06, 0.55)
    }

    pub fn clamped_blur(&self) -> f64 {
        self.background_blur.clamp(0.0, 40.0)
    }

    pub fn clamped_border(&self) -> f64 {
        self.border_intensity.clamp(0.08, 1.0)
    }

    pub fn clamped_glow(&self) -> f64 {
        self.glow_intensity.clamp(0.0, 1.5)
    }

    pub fn clamped_speed(&self) -> f64 {
        self.animation_speed.clamp(0.4, 2.0)
    }

    pub fn clamped_type(&self) -> f64 {
        self.typography_scale.clamp(0.7, 1.55)
    }

    pub fn clamped_audio(&self) -> f64 {
        self.audio_reactivity.clamp(0.0, 2.0)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BackgroundAppearanceSettings {
    pub source_mode: BackgroundSourceMode,
    pub motion_mode: BackgroundMotionMode,
    pub position: BackgroundPosition,
    pub blur: f64,
    pub darkness: f64,
    pub opacity: f64,
}

impl Default for BackgroundAppearanceSettings {
    fn default() -> Self {
        Self {
            source_mode: BackgroundSourceMode::OriginalImage,
            motion_mode: BackgroundMotionMode::SubtleMovement,
            position: BackgroundPosition::Center,
            blur: 0.0,
            darkness: 0.38,
            opacity: 1.0,
        }
    }
}

impl BackgroundAppearanceSettings {
    pub fn shows_actual_image(&self) -> bool {
        self.source_mode == BackgroundSourceMode::OriginalImage
    }

    pub fn clamped_blur(&self) -> f64 {
        self.blur.clamp(0.0, 40.0)
    }

    pub fn clamped_darkness(&self) -> f64 {
        self.darkness.clamp(0.0, 0.90)
    }

    pub fn clamped_opacity(&self) -> f64 {
        self.opacity.clamp(0.05, 1.0)
    }
}

/// Wire-compatible equivalent of Swift `PersistedState` in `Models.swift`.
///
/// Secrets (`musixmatchAPIKey`, `ciderAppToken`) are intentionally NOT fields on this
/// struct and are never stored in plaintext or emitted in JSON. Unknown legacy secret
/// keys in incoming JSON are ignored during deserialization and dropped on re-serialization.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PersistedState {
    pub selected_style: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_experience: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kinetic_typography: Option<KineticTypographySettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub notification_flow: Option<NotificationFlowSettings>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub app_theme: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_motion_system: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_motion_director: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub semantic_motion_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_direction_profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub composition_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active_sequence_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_speed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_depth: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_particle_density: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_complexity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_material: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub motion_camera_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_preset: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_director_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_duration: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset_intensity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub film_grain_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ambient_particles_enabled: Option<bool>,
    pub selected_player: String,
    pub font_name: String,
    pub text_scale: f64,
    pub text_color: String,
    pub accent_color: String,
    pub secondary_color: String,
    pub match_artwork: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_source_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_motion_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_position: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_blur: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_darkness: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub background_opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub custom_background_image_path: Option<String>,
    pub overlay_enabled: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay_always_on_top: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay_opacity: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub overlay_placement: Option<OverlayPlacement>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_lyrics_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cinema_animation_speed: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cinema_background_blur: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lrclib_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyrics_ovh_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub offline_only_mode: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub isrc_enrichment_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub auto_bluetooth_delay: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub track_notifications_enabled: Option<bool>,
    pub keep_awake: bool,
    #[serde(rename = "displayIDs")]
    pub display_ids: Vec<String>,
    pub pinned_styles: Vec<String>,
    pub per_track_offsets: HashMap<String, f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_identity: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lyric_folder_path: Option<String>,
}

/// Sanitized in-memory settings matching `AppModel.restore()` and `AppModel.persist()`.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSettings {
    pub selected_style: StyleID,
    pub selected_engine: AnimationEngineKind,
    pub active_experience: LyricExperienceMode,
    pub kinetic_typography: KineticTypographySettings,
    pub notification_flow: NotificationFlowSettings,
    pub app_theme: AppThemeID,
    pub selected_motion_system: MotionSystemID,
    pub auto_motion_director: bool,
    pub semantic_motion_enabled: bool,
    pub art_direction_profile: ArtDirectionProfile,
    pub composition_mode: CompositionMode,
    pub active_sequence_name: String,
    pub motion_speed: f64,
    pub motion_depth: f64,
    pub motion_particle_density: f64,
    pub motion_complexity: f64,
    pub motion_material: MotionMaterialID,
    pub motion_camera_mode: MotionCameraMode,
    pub selected_preset: AnimationPresetID,
    pub auto_director_enabled: bool,
    pub preset_duration: f64,
    pub preset_intensity: f64,
    pub film_grain_enabled: bool,
    pub ambient_particles_enabled: bool,
    pub selected_player: PlayerChoice,
    pub font_name: String,
    pub text_scale: f64,
    pub text_color: RgbColor,
    pub accent_color: RgbColor,
    pub secondary_color: RgbColor,
    pub match_artwork: bool,
    pub background: BackgroundAppearanceSettings,
    pub custom_background_image_path: Option<String>,
    pub overlay_enabled: bool,
    pub overlay_always_on_top: bool,
    pub overlay_opacity: f64,
    pub overlay_placement: OverlayPlacement,
    pub flow_lyrics_enabled: bool,
    pub cinema_animation_speed: f64,
    pub cinema_background_blur: bool,
    pub lrclib_enabled: bool,
    pub lyrics_ovh_enabled: bool,
    pub offline_only_mode: bool,
    pub isrc_enrichment_enabled: bool,
    pub auto_bluetooth_delay: bool,
    pub track_notifications_enabled: bool,
    pub keep_awake: bool,
    pub display_ids: Vec<String>,
    pub pinned_styles: Vec<StyleID>,
    pub per_track_offsets: HashMap<String, f64>,
    pub selected_identity: Option<String>,
    pub lyric_folder_path: Option<String>,
}

impl Default for ResolvedSettings {
    fn default() -> Self {
        Self {
            selected_style: StyleID::Ship,
            selected_engine: AnimationEngineKind::Kinetic,
            active_experience: LyricExperienceMode::Standard,
            kinetic_typography: KineticTypographySettings::default(),
            notification_flow: NotificationFlowSettings::default(),
            app_theme: AppThemeID::WarmPaper,
            selected_motion_system: MotionSystemID::Perspective3DTypography,
            auto_motion_director: true,
            semantic_motion_enabled: true,
            art_direction_profile: ArtDirectionProfile::Auto,
            composition_mode: CompositionMode::Immersive,
            active_sequence_name: String::new(),
            motion_speed: 1.0,
            motion_depth: 1.0,
            motion_particle_density: 1.0,
            motion_complexity: 1.0,
            motion_material: MotionMaterialID::Auto,
            motion_camera_mode: MotionCameraMode::Auto,
            selected_preset: AnimationPresetID::WordSlam,
            auto_director_enabled: true,
            preset_duration: 1.0,
            preset_intensity: 1.0,
            film_grain_enabled: true,
            ambient_particles_enabled: true,
            selected_player: PlayerChoice::Automatic,
            font_name: DEFAULT_FONT_FAMILY.to_string(),
            text_scale: 1.0,
            text_color: RgbColor::from_hex(DEFAULT_TEXT_COLOR_HEX),
            accent_color: RgbColor::from_hex(DEFAULT_ACCENT_COLOR_HEX),
            secondary_color: RgbColor::from_hex(DEFAULT_SECONDARY_COLOR_HEX),
            match_artwork: false,
            background: BackgroundAppearanceSettings::default(),
            custom_background_image_path: None,
            overlay_enabled: false,
            overlay_always_on_top: true,
            overlay_opacity: 1.0,
            overlay_placement: OverlayPlacement::Bottom,
            flow_lyrics_enabled: false,
            cinema_animation_speed: 1.0,
            cinema_background_blur: true,
            lrclib_enabled: true,
            lyrics_ovh_enabled: true,
            offline_only_mode: false,
            isrc_enrichment_enabled: true,
            auto_bluetooth_delay: true,
            track_notifications_enabled: false,
            keep_awake: false,
            display_ids: Vec::new(),
            pinned_styles: vec![StyleID::Ship],
            per_track_offsets: HashMap::new(),
            selected_identity: None,
            lyric_folder_path: None,
        }
    }
}

impl ResolvedSettings {
    /// Mirrors Swift `AppModel.restore()` defaults and clamping verbatim.
    pub fn from_persisted(state: PersistedState) -> Self {
        Self {
            selected_style: StyleID::from_raw(&state.selected_style).unwrap_or(StyleID::Ship),
            selected_engine: state
                .selected_engine
                .as_deref()
                .and_then(AnimationEngineKind::from_raw)
                .unwrap_or(AnimationEngineKind::Kinetic),
            active_experience: state
                .active_experience
                .as_deref()
                .and_then(LyricExperienceMode::from_raw)
                .unwrap_or(LyricExperienceMode::Standard),
            kinetic_typography: state.kinetic_typography.unwrap_or_default(),
            notification_flow: state.notification_flow.unwrap_or_default(),
            app_theme: state
                .app_theme
                .as_deref()
                .and_then(AppThemeID::from_raw)
                .unwrap_or(AppThemeID::WarmPaper),
            selected_motion_system: state
                .selected_motion_system
                .as_deref()
                .and_then(MotionSystemID::from_raw)
                .unwrap_or(MotionSystemID::Perspective3DTypography),
            auto_motion_director: state.auto_motion_director.unwrap_or(true),
            semantic_motion_enabled: state.semantic_motion_enabled.unwrap_or(true),
            art_direction_profile: state
                .art_direction_profile
                .as_deref()
                .and_then(ArtDirectionProfile::from_raw)
                .unwrap_or(ArtDirectionProfile::Auto),
            composition_mode: state
                .composition_mode
                .as_deref()
                .and_then(CompositionMode::from_raw)
                .unwrap_or(CompositionMode::Immersive),
            active_sequence_name: state.active_sequence_name.unwrap_or_default(),
            motion_speed: state.motion_speed.unwrap_or(1.0).clamp(0.3, 2.0),
            motion_depth: state.motion_depth.unwrap_or(1.0).clamp(0.2, 2.0),
            motion_particle_density: state.motion_particle_density.unwrap_or(1.0).clamp(0.1, 2.0),
            motion_complexity: state.motion_complexity.unwrap_or(1.0).clamp(0.2, 2.0),
            motion_material: state
                .motion_material
                .as_deref()
                .and_then(MotionMaterialID::from_raw)
                .unwrap_or(MotionMaterialID::Auto),
            motion_camera_mode: state
                .motion_camera_mode
                .as_deref()
                .and_then(MotionCameraMode::from_raw)
                .unwrap_or(MotionCameraMode::Auto),
            selected_preset: state
                .selected_preset
                .as_deref()
                .and_then(AnimationPresetID::from_raw)
                .unwrap_or(AnimationPresetID::WordSlam),
            auto_director_enabled: state.auto_director_enabled.unwrap_or(true),
            preset_duration: state.preset_duration.unwrap_or(1.0).clamp(0.5, 2.0),
            preset_intensity: state.preset_intensity.unwrap_or(1.0).clamp(0.3, 1.8),
            film_grain_enabled: state.film_grain_enabled.unwrap_or(true),
            ambient_particles_enabled: state.ambient_particles_enabled.unwrap_or(true),
            selected_player: PlayerChoice::from_raw(&state.selected_player)
                .unwrap_or(PlayerChoice::Automatic),
            font_name: state.font_name,
            text_scale: state.text_scale,
            text_color: RgbColor::from_hex(&state.text_color),
            accent_color: RgbColor::from_hex(&state.accent_color),
            secondary_color: RgbColor::from_hex(&state.secondary_color),
            match_artwork: state.match_artwork,
            background: BackgroundAppearanceSettings {
                source_mode: state
                    .background_source_mode
                    .as_deref()
                    .and_then(BackgroundSourceMode::from_raw)
                    .unwrap_or(BackgroundSourceMode::OriginalImage),
                motion_mode: state
                    .background_motion_mode
                    .as_deref()
                    .and_then(BackgroundMotionMode::from_raw)
                    .unwrap_or(BackgroundMotionMode::SubtleMovement),
                position: state
                    .background_position
                    .as_deref()
                    .and_then(BackgroundPosition::from_raw)
                    .unwrap_or(BackgroundPosition::Center),
                blur: state.background_blur.unwrap_or(0.0).clamp(0.0, 40.0),
                darkness: state.background_darkness.unwrap_or(0.38).clamp(0.0, 0.90),
                opacity: state.background_opacity.unwrap_or(1.0).clamp(0.05, 1.0),
            },
            custom_background_image_path: state.custom_background_image_path,
            overlay_enabled: state.overlay_enabled,
            overlay_always_on_top: state.overlay_always_on_top.unwrap_or(true),
            overlay_opacity: state.overlay_opacity.unwrap_or(1.0).clamp(0.2, 1.0),
            overlay_placement: state.overlay_placement.unwrap_or(OverlayPlacement::Bottom),
            flow_lyrics_enabled: state.flow_lyrics_enabled.unwrap_or(false),
            cinema_animation_speed: state.cinema_animation_speed.unwrap_or(1.0).clamp(0.5, 1.75),
            cinema_background_blur: state.cinema_background_blur.unwrap_or(true),
            lrclib_enabled: state.lrclib_enabled.unwrap_or(true),
            lyrics_ovh_enabled: state.lyrics_ovh_enabled.unwrap_or(true),
            offline_only_mode: state.offline_only_mode.unwrap_or(false),
            isrc_enrichment_enabled: state.isrc_enrichment_enabled.unwrap_or(true),
            auto_bluetooth_delay: state.auto_bluetooth_delay.unwrap_or(true),
            track_notifications_enabled: state.track_notifications_enabled.unwrap_or(false),
            keep_awake: state.keep_awake,
            display_ids: dedup_preserve_order(state.display_ids),
            pinned_styles: dedup_preserve_order(
                state
                    .pinned_styles
                    .iter()
                    .filter_map(|raw| StyleID::from_raw(raw)),
            ),
            per_track_offsets: state.per_track_offsets,
            selected_identity: state.selected_identity,
            lyric_folder_path: state.lyric_folder_path,
        }
    }

    /// Mirrors Swift `AppModel.persist()`, omitting secrets and clamping `overlayOpacity`.
    pub fn to_persisted(&self) -> PersistedState {
        PersistedState {
            selected_style: self.selected_style.raw_value().to_string(),
            selected_engine: Some(self.selected_engine.raw_value().to_string()),
            active_experience: Some(self.active_experience.raw_value().to_string()),
            kinetic_typography: Some(self.kinetic_typography.clone()),
            notification_flow: Some(self.notification_flow.clone()),
            app_theme: Some(self.app_theme.raw_value().to_string()),
            selected_motion_system: Some(self.selected_motion_system.raw_value().to_string()),
            auto_motion_director: Some(self.auto_motion_director),
            semantic_motion_enabled: Some(self.semantic_motion_enabled),
            art_direction_profile: Some(self.art_direction_profile.raw_value().to_string()),
            composition_mode: Some(self.composition_mode.raw_value().to_string()),
            active_sequence_name: Some(self.active_sequence_name.clone()),
            motion_speed: Some(self.motion_speed),
            motion_depth: Some(self.motion_depth),
            motion_particle_density: Some(self.motion_particle_density),
            motion_complexity: Some(self.motion_complexity),
            motion_material: Some(self.motion_material.raw_value().to_string()),
            motion_camera_mode: Some(self.motion_camera_mode.raw_value().to_string()),
            selected_preset: Some(self.selected_preset.raw_value().to_string()),
            auto_director_enabled: Some(self.auto_director_enabled),
            preset_duration: Some(self.preset_duration),
            preset_intensity: Some(self.preset_intensity),
            film_grain_enabled: Some(self.film_grain_enabled),
            ambient_particles_enabled: Some(self.ambient_particles_enabled),
            selected_player: self.selected_player.raw_value().to_string(),
            font_name: self.font_name.clone(),
            text_scale: self.text_scale,
            text_color: self.text_color.to_hex_string(),
            accent_color: self.accent_color.to_hex_string(),
            secondary_color: self.secondary_color.to_hex_string(),
            match_artwork: self.match_artwork,
            background_source_mode: Some(self.background.source_mode.raw_value().to_string()),
            background_motion_mode: Some(self.background.motion_mode.raw_value().to_string()),
            background_position: Some(self.background.position.raw_value().to_string()),
            background_blur: Some(self.background.blur),
            background_darkness: Some(self.background.darkness),
            background_opacity: Some(self.background.opacity),
            custom_background_image_path: self.custom_background_image_path.clone(),
            overlay_enabled: self.overlay_enabled,
            overlay_always_on_top: Some(self.overlay_always_on_top),
            overlay_opacity: Some(self.overlay_opacity.clamp(0.2, 1.0)),
            overlay_placement: Some(self.overlay_placement),
            flow_lyrics_enabled: Some(self.flow_lyrics_enabled),
            cinema_animation_speed: Some(self.cinema_animation_speed),
            cinema_background_blur: Some(self.cinema_background_blur),
            lrclib_enabled: Some(self.lrclib_enabled),
            lyrics_ovh_enabled: Some(self.lyrics_ovh_enabled),
            offline_only_mode: Some(self.offline_only_mode),
            isrc_enrichment_enabled: Some(self.isrc_enrichment_enabled),
            auto_bluetooth_delay: Some(self.auto_bluetooth_delay),
            track_notifications_enabled: Some(self.track_notifications_enabled),
            keep_awake: self.keep_awake,
            display_ids: self.display_ids.clone(),
            pinned_styles: self
                .pinned_styles
                .iter()
                .map(|style| style.raw_value().to_string())
                .collect(),
            per_track_offsets: self.per_track_offsets.clone(),
            selected_identity: self.selected_identity.clone(),
            lyric_folder_path: self.lyric_folder_path.clone(),
        }
    }
}

/// Deduplicates items deterministically while preserving first-seen order.
/// Swift `Set` enforces uniqueness without guaranteeing iteration order; this preserves
/// the uniqueness invariant without changing the public `Vec` field types or adding dependencies.
fn dedup_preserve_order<T: Eq + Hash + Clone>(iter: impl IntoIterator<Item = T>) -> Vec<T> {
    let mut seen = HashSet::new();
    iter.into_iter()
        .filter(|item| seen.insert(item.clone()))
        .collect()
}
