use crate::mpv::{
    node::{NodeValue, convert_node, string_from_c},
    sys,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EndFileReason {
    Eof,
    Stop,
    Quit,
    Error,
    Redirect,
    Unknown(u32),
}

impl EndFileReason {
    fn from_raw(raw: sys::mpv_end_file_reason) -> Self {
        match raw {
            sys::mpv_end_file_reason_MPV_END_FILE_REASON_EOF => Self::Eof,
            sys::mpv_end_file_reason_MPV_END_FILE_REASON_STOP => Self::Stop,
            sys::mpv_end_file_reason_MPV_END_FILE_REASON_QUIT => Self::Quit,
            sys::mpv_end_file_reason_MPV_END_FILE_REASON_ERROR => Self::Error,
            sys::mpv_end_file_reason_MPV_END_FILE_REASON_REDIRECT => Self::Redirect,
            other => Self::Unknown(other),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum MpvEvent {
    None,
    Shutdown,
    Log {
        prefix: String,
        level: String,
        text: String,
    },
    PropertyChange {
        userdata: u64,
        value: NodeValue,
    },
    CommandReply {
        userdata: u64,
        error: i32,
        result: NodeValue,
    },
    SetPropertyReply {
        userdata: u64,
        error: i32,
    },
    GetPropertyReply {
        userdata: u64,
        error: i32,
        value: NodeValue,
    },
    StartFile {
        playlist_entry_id: i64,
    },
    EndFile {
        reason: EndFileReason,
        error: i32,
        playlist_entry_id: i64,
    },
    FileLoaded,
    Idle,
    VideoReconfig,
    AudioReconfig,
    Seek,
    PlaybackRestart,
    QueueOverflow,
    Hook {
        id: u64,
    },
    Other,
}

fn property_value(data: *mut std::ffi::c_void) -> NodeValue {
    if data.is_null() {
        return NodeValue::None;
    }

    let property = unsafe { &*data.cast::<sys::mpv_event_property>() };

    if property.format != sys::mpv_format_MPV_FORMAT_NODE || property.data.is_null() {
        return NodeValue::None;
    }
    convert_node(property.data.cast::<sys::mpv_node>())
}

pub(crate) fn convert_event(event: *mut sys::mpv_event) -> MpvEvent {
    if event.is_null() {
        return MpvEvent::None;
    }

    let event = unsafe { &*event };
    match event.event_id {
        sys::mpv_event_id_MPV_EVENT_NONE => MpvEvent::None,
        sys::mpv_event_id_MPV_EVENT_SHUTDOWN => MpvEvent::Shutdown,
        sys::mpv_event_id_MPV_EVENT_LOG_MESSAGE if !event.data.is_null() => {
            let message = unsafe { &*event.data.cast::<sys::mpv_event_log_message>() };
            MpvEvent::Log {
                prefix: string_from_c(message.prefix).unwrap_or_default(),
                level: string_from_c(message.level).unwrap_or_default(),
                text: string_from_c(message.text)
                    .unwrap_or_default()
                    .trim_end()
                    .to_owned(),
            }
        }
        sys::mpv_event_id_MPV_EVENT_PROPERTY_CHANGE => MpvEvent::PropertyChange {
            userdata: event.reply_userdata,
            value: property_value(event.data),
        },
        sys::mpv_event_id_MPV_EVENT_GET_PROPERTY_REPLY => MpvEvent::GetPropertyReply {
            userdata: event.reply_userdata,
            error: event.error,
            value: property_value(event.data),
        },
        sys::mpv_event_id_MPV_EVENT_SET_PROPERTY_REPLY => MpvEvent::SetPropertyReply {
            userdata: event.reply_userdata,
            error: event.error,
        },
        sys::mpv_event_id_MPV_EVENT_COMMAND_REPLY => {
            let result = if event.error >= 0 && !event.data.is_null() {
                let command = unsafe { &*event.data.cast::<sys::mpv_event_command>() };
                convert_node(&command.result)
            } else {
                NodeValue::None
            };
            MpvEvent::CommandReply {
                userdata: event.reply_userdata,
                error: event.error,
                result,
            }
        }
        sys::mpv_event_id_MPV_EVENT_START_FILE if !event.data.is_null() => {
            let start = unsafe { &*event.data.cast::<sys::mpv_event_start_file>() };
            MpvEvent::StartFile {
                playlist_entry_id: start.playlist_entry_id,
            }
        }
        sys::mpv_event_id_MPV_EVENT_END_FILE if !event.data.is_null() => {
            let end = unsafe { &*event.data.cast::<sys::mpv_event_end_file>() };
            MpvEvent::EndFile {
                reason: EndFileReason::from_raw(end.reason),
                error: end.error,
                playlist_entry_id: end.playlist_entry_id,
            }
        }
        sys::mpv_event_id_MPV_EVENT_FILE_LOADED => MpvEvent::FileLoaded,
        sys::mpv_event_id_MPV_EVENT_IDLE => MpvEvent::Idle,
        sys::mpv_event_id_MPV_EVENT_VIDEO_RECONFIG => MpvEvent::VideoReconfig,
        sys::mpv_event_id_MPV_EVENT_AUDIO_RECONFIG => MpvEvent::AudioReconfig,
        sys::mpv_event_id_MPV_EVENT_SEEK => MpvEvent::Seek,
        sys::mpv_event_id_MPV_EVENT_PLAYBACK_RESTART => MpvEvent::PlaybackRestart,
        sys::mpv_event_id_MPV_EVENT_QUEUE_OVERFLOW => MpvEvent::QueueOverflow,
        sys::mpv_event_id_MPV_EVENT_HOOK if !event.data.is_null() => MpvEvent::Hook {
            id: unsafe { &*event.data.cast::<sys::mpv_event_hook>() }.id,
        },
        _ => MpvEvent::Other,
    }
}
