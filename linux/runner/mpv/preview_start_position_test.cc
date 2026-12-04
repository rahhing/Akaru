#include "preview_start_position.h"

#include <mpv/client.h>
#include <iostream>

int main(int argc, char** argv) {
  // Fatal GLib warnings catch an invalid g_ascii_formatd format string.
  g_log_set_always_fatal(G_LOG_LEVEL_CRITICAL);
  const std::string start = PreviewStartPosition(1234567);
  if (start != "+1234.567") {
    std::cerr << "Unexpected preview start: " << start << '\n';
    return 1;
  }
  mpv_handle* mpv = mpv_create();
  if (mpv == nullptr) return 1;
  const int result = mpv_set_option_string(mpv, "start", start.c_str());
  mpv_terminate_destroy(mpv);
  if (result < 0) {
    std::cerr << "mpv rejected the preview start option\n";
    return 1;
  }
  if (argc > 1) {
    mpv = mpv_create();
    if (mpv == nullptr) return 1;
    mpv_set_option_string(mpv, "config", "no");
    mpv_set_option_string(mpv, "vo", "null");
    mpv_set_option_string(mpv, "ao", "null");
    mpv_set_option_string(mpv, "pause", "yes");
    const std::string seek = PreviewStartPosition(3250);
    if (mpv_set_option_string(mpv, "start", seek.c_str()) < 0 || mpv_initialize(mpv) < 0) return 1;
    const char* command[] = {"loadfile", argv[1], nullptr};
    if (mpv_command(mpv, command) < 0) return 1;
    bool restarted = false;
    for (int i = 0; i < 100; ++i) {
      const auto* event = mpv_wait_event(mpv, 0.1);
      if (event->event_id == MPV_EVENT_PLAYBACK_RESTART) {
        restarted = true;
        break;
      }
      if (event->event_id == MPV_EVENT_END_FILE) break;
    }
    double position = 0;
    const int status = mpv_get_property(mpv, "time-pos", MPV_FORMAT_DOUBLE, &position);
    mpv_terminate_destroy(mpv);
    if (!restarted || status < 0 || position < 3.0) {
      std::cerr << "Preview did not start at the requested position: " << position << '\n';
      return 1;
    }
  }
  return 0;
}
