use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(default)]
pub struct Metadata {
    pub season_number: Vec<String>,
    pub part_number: Vec<String>,
    pub title: String,
    pub formatted_title: String,
    pub anime_type: Vec<String>,
    pub year: String,
    pub audio_term: Vec<String>,
    pub device_compatibility: Vec<String>,
    pub episode_number: Vec<String>,
    pub other_episode_number: Vec<String>,
    pub episode_number_alt: Vec<String>,
    pub episode_title: String,
    pub file_checksum: String,
    pub file_extension: String,
    pub file_name: String,
    pub language: Vec<String>,
    pub release_group: String,
    pub release_information: Vec<String>,
    pub release_version: Vec<String>,
    pub source: Vec<String>,
    pub subtitles: Vec<String>,
    pub video_resolution: String,
    pub video_term: Vec<String>,
    pub volume_number: Vec<String>,
}
