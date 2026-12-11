use satra_servers::{MediaKind, MediaRequest, PlaybackRequest, ServerFeature, scalar, segment};
use serde_json::{Value, json};

use crate::{MediaBrowserClient, duration_ticks};

impl MediaBrowserClient {
    pub(crate) fn playback_info_request(&self, request: &PlaybackRequest) -> MediaRequest {
        let bitrate = request.max_bitrate.unwrap_or(100_000_000);
        let mut fields = json!({
            "MaxStreamingBitrate": bitrate,
            "StartTimeTicks": duration_ticks(request.start),
            "AutoOpenLiveStream": false,
            "EnableDirectPlay": !request.burn_subtitles,
            "EnableDirectStream": !request.burn_subtitles,
            "EnableTranscoding": true,
        });

        if let Some(version) = &request.version {
            fields["MediaSourceId"] = json!(version.as_str());
        }
        if let Some(audio) = request.audio_stream {
            fields["AudioStreamIndex"] = json!(audio);
        }
        if let Some(subtitle) = request.subtitle_stream {
            fields["SubtitleStreamIndex"] = json!(subtitle);
        }

        let mut wire = MediaRequest::write(
            "POST",
            format!("/Items/{}/PlaybackInfo", segment(request.item.as_str())),
        )
        .param("userId", &self.user);

        if let Some(fields) = fields.as_object() {
            for (key, value) in fields {
                let value = scalar(value).unwrap_or_else(|| value.to_string());

                wire = wire.param(key, value);
            }
        }

        fields["UserId"] = json!(self.user);
        fields["DeviceProfile"] = if request.kind == MediaKind::Track {
            music_profile(bitrate)
        } else {
            self.device_profile(bitrate, request.burn_subtitles)
        };

        wire.body(fields)
    }

    fn device_profile(&self, bitrate: u32, burn: bool) -> Value {
        let codecs = if self.profile.supports(ServerFeature::Av1Transcode) {
            "av1,hevc,h264"
        } else {
            "hevc,h264"
        };
        let mut subtitles: Vec<_> = ["srt", "ass", "ssa", "vtt", "pgssub", "dvdsub", "dvbsub"]
            .into_iter()
            .map(|format| json!({ "Format": format, "Method": "Embed" }))
            .collect();

        if !burn {
            subtitles.extend(
                ["srt", "ass", "ssa", "vtt"]
                    .into_iter()
                    .map(|format| json!({ "Format": format, "Method": "External" })),
            );
        }

        json!({
            "Name": "Satra",
            "MaxStreamingBitrate": bitrate,
            "CodecProfiles": [],
            "TranscodingProfiles": [
                { "Type": "Video", "Container": "mp4", "Protocol": "hls", "VideoCodec": codecs, "AudioCodec": "aac,mp3,ac3,eac3,flac,opus,dts,truehd" },
                { "Type": "Video", "Container": "ts", "Protocol": "hls", "VideoCodec": "hevc,h264", "AudioCodec": "aac,mp3,ac3,eac3,opus,dts" }
            ],
            "DirectPlayProfiles": [
                { "Type": "Video", "Container": "mp4,mkv,m4v,webm,mov,ts,mpegts", "VideoCodec": "h264,hevc,av1,vp9,vp8,mpeg2video,mpeg4,vc1" }
            ],
            "SubtitleProfiles": subtitles
        })
    }
}

fn music_profile(bitrate: u32) -> Value {
    json!({
        "Name": "Satra",
        "MaxStreamingBitrate": bitrate,
        "MusicStreamingTranscodingBitrate": 320_000,
        "CodecProfiles": [],
        "TranscodingProfiles": [
            { "Type": "Audio", "Container": "mp3", "AudioCodec": "mp3", "Protocol": "http", "Context": "Streaming" }
        ],
        "DirectPlayProfiles": [
            { "Type": "Audio", "Container": "mp3,aac,m4a,mp4,flac,wav,ogg,oga,opus,webm,alac,wma,mka,aiff" }
        ],
        "SubtitleProfiles": []
    })
}
