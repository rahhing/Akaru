use crate::schema::{PreferenceValue, Setting};

#[derive(PartialEq, Eq)]
enum ValueType {
    Bool,
    Int,
    Double,
    String,
    StringList,
}

fn policy(key: &str, scoped: bool) -> Option<ValueType> {
    if scoped {
        if matches!(key, "library_filters" | "library_order")
            || [
                "library_filters_",
                "library_sort_",
                "library_grouping_",
                "library_tab_",
            ]
            .iter()
            .any(|prefix| {
                key.strip_prefix(prefix)
                    .is_some_and(|suffix| !suffix.is_empty())
            })
        {
            return Some(ValueType::String);
        }

        return None;
    }

    Some(match key {
        "ambient_lighting"
        | "android_use_exoplayer"
        | "audio_downmix_normalize"
        | "audio_normalization"
        | "audio_passthrough"
        | "auto_check_updates_on_startup"
        | "auto_hide_performance_overlay"
        | "auto_pip"
        | "auto_play_next_episode"
        | "auto_remove_watched_downloads"
        | "background_download_warning_ack"
        | "card_hover_lift"
        | "click_video_toggles_playback"
        | "darken_mobile_backdrop"
        | "direct_play_covered_quality"
        | "disable_dolby_vision"
        | "download_include_specials"
        | "download_on_wifi_only"
        | "enable_anilist_scrobble"
        | "enable_companion_remote_server"
        | "enable_debug_logging"
        | "enable_discord_rpc"
        | "enable_hardware_decoding"
        | "enable_hdr"
        | "enable_mal_scrobble"
        | "enable_mdblist_scrobble"
        | "enable_simkl_scrobble"
        | "enable_trakt_scrobble"
        | "enable_trakt_watched_sync"
        | "exit_fullscreen_on_player_close"
        | "focus_glow"
        | "follow_server_track_selections"
        | "force_skip_marker_fallback"
        | "force_tv_mode"
        | "gesture_brightness_swipe"
        | "gesture_pinch_to_zoom"
        | "gesture_volume_swipe"
        | "group_libraries_by_server"
        | "hide_spoilers"
        | "liquid_glass"
        | "live_tv_default_favorites"
        | "match_content_frame_rate"
        | "match_content_resolution"
        | "match_dynamic_range"
        | "match_refresh_rate"
        | "player_always_on_top"
        | "remember_brightness_level"
        | "remember_track_selections"
        | "require_profile_selection_on_open"
        | "resume_music_on_launch"
        | "rotation_locked"
        | "search_in_top_bar"
        | "separate_bottom_search_button"
        | "show_chapter_markers_on_timeline"
        | "show_episode_number_on_cards"
        | "show_explore_tab"
        | "show_hero_section"
        | "show_mobile_live_tv"
        | "show_nav_bar_labels"
        | "show_performance_overlay"
        | "show_season_posters_on_tabs"
        | "show_server_name_on_hubs"
        | "show_unwatched_count"
        | "show_watched_indicators"
        | "shuffle_starts_from_beginning"
        | "start_in_fullscreen"
        | "subtitle_anchor_to_screen"
        | "subtitle_bold"
        | "subtitle_italic"
        | "subtitle_use_margins"
        | "tunneled_playback"
        | "tv_corner_spotlight_backdrop"
        | "tv_full_card_layout"
        | "use_classic_mobile_backdrop"
        | "use_external_player"
        | "use_global_hubs"
        | "video_player_navigation_enabled" => ValueType::Bool,
        "audio_sync_offset"
        | "auto_skip_delay"
        | "default_box_fit_mode"
        | "display_switch_delay"
        | "downmix_center_boost"
        | "library_density"
        | "max_volume"
        | "play_next_countdown"
        | "rewind_on_resume"
        | "seek_time_large"
        | "seek_time_small"
        | "sleep_timer_duration"
        | "subtitle_background_opacity"
        | "subtitle_border_size"
        | "subtitle_font_size"
        | "subtitle_position"
        | "subtitle_sync_offset" => ValueType::Int,
        "automotive_ui_scale"
        | "default_playback_speed"
        | "default_video_zoom"
        | "desktop_ui_scale"
        | "glass_background_brightness"
        | "glass_blur_amount"
        | "liquid_glass_opacity"
        | "mobile_backdrop_darkness"
        | "music_volume"
        | "pill_corner_radius"
        | "shelf_heading_hover_opacity"
        | "spotlight_artwork_opacity"
        | "volume" => ValueType::Double,
        "app_locale"
        | "audio_channel_limit"
        | "box_fit_scope"
        | "cellular_quality_preset"
        | "continue_watching_action"
        | "credits_pattern"
        | "default_quality_preset"
        | "deinterlace_mode"
        | "dv_conversion_mode"
        | "episode_action"
        | "episode_poster_mode"
        | "global_shader_preset"
        | "grid_spacing"
        | "hdr_sdr_conversion"
        | "hdr_tone_mapping"
        | "intro_pattern"
        | "keyboard_hotkeys"
        | "music_quality_preset"
        | "playback_buffer_tier"
        | "playback_speed_scope"
        | "shader_preset_scope"
        | "skip_credits_mode"
        | "skip_intro_mode"
        | "specials_ordering"
        | "startup_section"
        | "sub_ass_override"
        | "subtitle_background_color"
        | "subtitle_border_color"
        | "subtitle_render_resolution"
        | "subtitle_search_language"
        | "subtitle_text_color"
        | "sync_offset_scope"
        | "tracker_library_filter_mode_anilist"
        | "tracker_library_filter_mode_mal"
        | "tracker_library_filter_mode_mdblist"
        | "tracker_library_filter_mode_simkl"
        | "tracker_library_filter_mode_trakt"
        | "video_zoom_scope"
        | "view_mode"
        | "visual_effects" => ValueType::String,
        "tracker_library_filter_ids_anilist"
        | "tracker_library_filter_ids_mal"
        | "tracker_library_filter_ids_mdblist"
        | "tracker_library_filter_ids_simkl"
        | "tracker_library_filter_ids_trakt" => ValueType::StringList,
        _ => return None,
    })
}

pub(crate) fn allowed(setting: &Setting) -> bool {
    let value = match &setting.value {
        PreferenceValue::Bool(_) => ValueType::Bool,
        PreferenceValue::Int(_) => ValueType::Int,
        PreferenceValue::Double(value) if value.is_finite() => ValueType::Double,
        PreferenceValue::Double(_) => return false,
        PreferenceValue::String(_) => ValueType::String,
        PreferenceValue::StringList(_) => ValueType::StringList,
    };

    policy(&setting.key, setting.profile_id.is_some()) == Some(value)
}
