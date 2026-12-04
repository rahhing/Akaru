#pragma once

#include <glib.h>
#include <cstdint>
#include <string>

// mpv's leading + makes the offset relative to the file's start timestamp.
inline std::string PreviewStartPosition(int64_t start_ms) {
  char value[G_ASCII_DTOSTR_BUF_SIZE];
  g_ascii_formatd(value, sizeof(value), "%+.3f", static_cast<double>(start_ms) / 1000.0);
  return value;
}
