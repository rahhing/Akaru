cmake_minimum_required(VERSION 3.13)
project(runner LANGUAGES CXX)

add_executable(${BINARY_NAME}
  "main.cc"
  "my_application.cc"
  "vsync/flutter_vsync.cc"
  "mpv/mpv_player.cc"
  "mpv/mpv_plugin.cc"
  "mpv/mpv_preview_plugin.cc"
  "mpv/plane_render_executor.cc"
  "mpv/wayland_video_surface.cc"
  "${FLUTTER_MANAGED_DIR}/generated_plugin_registrant.cc"
)

apply_standard_settings(${BINARY_NAME})

# Check the actual mode-specific library after Flutter has assembled it.
add_custom_target(satra_vsync_engine_check
  COMMAND ${CMAKE_COMMAND} -DENGINE_LIBRARY=${FLUTTER_LIBRARY}
    -P ${CMAKE_CURRENT_SOURCE_DIR}/vsync/check_engine.cmake
)
add_dependencies(satra_vsync_engine_check flutter_assemble)
add_dependencies(${BINARY_NAME} satra_vsync_engine_check)

# apply_standard_settings asks for cxx_std_14, which current compilers satisfy
# with a gnu++17 default and so add no -std flag for. mpv_plugin.cc uses
# std::optional, so say 17 rather than inherit it from whatever the host
# compiler happens to default to.
target_compile_features(${BINARY_NAME} PRIVATE cxx_std_17)

add_definitions(-DAPPLICATION_ID="${APPLICATION_ID}")


# Wayland client + EGL back the native video plane (a wl_subsurface below the
# Flutter surface). GTK's Wayland backend already links these, but the runner
# calls them directly, so depend on them explicitly.
pkg_check_modules(WAYLAND_CLIENT REQUIRED IMPORTED_TARGET wayland-client)
pkg_check_modules(WAYLAND_EGL REQUIRED IMPORTED_TARGET wayland-egl)
pkg_check_modules(EGL REQUIRED IMPORTED_TARGET egl)
pkg_check_modules(MPV REQUIRED IMPORTED_TARGET mpv)
pkg_check_modules(EPOXY REQUIRED IMPORTED_TARGET epoxy)

option(SATRA_BUILD_VIDEO_OVERLAY_BLUR_TESTS "Build offscreen EGL video overlay blur tests" OFF)
if(SATRA_BUILD_VIDEO_OVERLAY_BLUR_TESTS)
  add_executable(video_overlay_blur_test "mpv/video_overlay_blur_test.cc")
  apply_standard_settings(video_overlay_blur_test)
  target_link_libraries(video_overlay_blur_test PRIVATE PkgConfig::EGL PkgConfig::EPOXY PkgConfig::GTK)
  add_test(NAME video_overlay_blur_test COMMAND video_overlay_blur_test)
  set_tests_properties(video_overlay_blur_test PROPERTIES ENVIRONMENT "EGL_PLATFORM=surfaceless")
endif()

# Vendored wayland-scanner output for color-management-v1 (staging), which backs
# HDR on the native video plane. Built separately because it is C (the runner is
# C++ only) and generated, so it must not be held to -Wall -Werror.
#
# Committed rather than generated at build time: the protocol only appeared in
# wayland-protocols 1.41, newer than the version the distributions this app is
# built for ship, so vendoring keeps the build working regardless of the host and
# adds no build dependency on wayland-scanner. The checked-in files came from
# wayland-protocols 1.49 via wayland-scanner 1.25.0; the interface is at version
# 3 and the client binds min(advertised, 3).
#
# To refresh, from a host with a new enough wayland-protocols - and do not
# hand-edit the results:
#
#   xml=/usr/share/wayland-protocols/staging/color-management/color-management-v1.xml
#   cp "$xml" linux/runner/wayland/
#   wayland-scanner client-header "$xml" linux/runner/wayland/color-management-v1-client-protocol.h
#   wayland-scanner private-code  "$xml" linux/runner/wayland/color-management-v1-protocol.c
enable_language(C)
add_library(wayland_protocols STATIC "wayland/color-management-v1-protocol.c")
target_include_directories(wayland_protocols PUBLIC "${CMAKE_CURRENT_SOURCE_DIR}/wayland")
target_link_libraries(wayland_protocols PUBLIC PkgConfig::WAYLAND_CLIENT)
target_compile_options(wayland_protocols PRIVATE -w)

add_library(simdutf STATIC "${simdutf_SOURCE_DIR}/simdutf.cpp")
target_include_directories(simdutf PUBLIC "${simdutf_SOURCE_DIR}")
target_compile_features(simdutf PUBLIC cxx_std_14)
target_compile_options(simdutf PRIVATE -w)

target_link_libraries(${BINARY_NAME} PRIVATE flutter)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::GTK)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::MPV)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::EPOXY)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::WAYLAND_CLIENT)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::WAYLAND_EGL)
target_link_libraries(${BINARY_NAME} PRIVATE PkgConfig::EGL)
target_link_libraries(${BINARY_NAME} PRIVATE wayland_protocols)
target_link_libraries(${BINARY_NAME} PRIVATE simdutf)

target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_SOURCE_DIR}")
target_include_directories(${BINARY_NAME} PRIVATE "${CMAKE_SOURCE_DIR}/../shared/cpp")

function(check_mpv_sanitizer_support SANITIZER_FLAG RESULT_VARIABLE)
  include(CheckCXXSourceCompiles)
  # Force an executable try-compile: sanitizer availability depends on the
  # runtime being linkable, not just on the compiler accepting the flag.
  set(CMAKE_TRY_COMPILE_TARGET_TYPE EXECUTABLE)
  set(CMAKE_REQUIRED_FLAGS "${SANITIZER_FLAG}")
  set(CMAKE_REQUIRED_LIBRARIES "${SANITIZER_FLAG}")
  check_cxx_source_compiles("int main() { return 0; }" ${RESULT_VARIABLE})
  set(${RESULT_VARIABLE} "${${RESULT_VARIABLE}}" PARENT_SCOPE)
endfunction()

option(SATRA_BUILD_MPV_PLAYER_LIFECYCLE_TESTS
  "Build the focused Linux mpv callback lifecycle and output colour space tests" OFF)
if(SATRA_BUILD_MPV_PLAYER_LIFECYCLE_TESTS)
  find_package(Threads REQUIRED)

  add_executable(mpv_player_lifecycle_test
    "mpv/mpv_player.cc"
    "mpv/mpv_player_lifecycle_test.cc"
  )
  apply_standard_settings(mpv_player_lifecycle_test)
  target_compile_definitions(mpv_player_lifecycle_test PRIVATE SATRA_MPV_PLAYER_LIFECYCLE_TEST=1)
  target_link_libraries(mpv_player_lifecycle_test PRIVATE flutter)
  target_link_libraries(mpv_player_lifecycle_test PRIVATE PkgConfig::GTK)
  target_link_libraries(mpv_player_lifecycle_test PRIVATE PkgConfig::MPV)
  target_link_libraries(mpv_player_lifecycle_test PRIVATE PkgConfig::EPOXY)
  target_link_libraries(mpv_player_lifecycle_test PRIVATE simdutf)
  target_link_libraries(mpv_player_lifecycle_test PRIVATE Threads::Threads)
  target_include_directories(mpv_player_lifecycle_test PRIVATE "${CMAKE_SOURCE_DIR}")
  target_include_directories(mpv_player_lifecycle_test PRIVATE "${CMAKE_SOURCE_DIR}/../shared/cpp")

  # The output-colour-space transaction reuses SATRA_MPV_PLAYER_LIFECYCLE_TEST
  # rather than defining its own: that define already means "mpv_player.cc is
  # being built for a focused test and exposes its injection seams", and the
  # transaction's seam is one more of those, in the same translation unit. A
  # second spelling would be two names for one condition and would leave each
  # test binary compiling the other's seam out for no reason.
  add_executable(mpv_player_hdr_output_test
    "mpv/mpv_player.cc"
    "mpv/mpv_player_hdr_output_test.cc"
  )
  apply_standard_settings(mpv_player_hdr_output_test)
  target_compile_definitions(mpv_player_hdr_output_test PRIVATE SATRA_MPV_PLAYER_LIFECYCLE_TEST=1)
  target_link_libraries(mpv_player_hdr_output_test PRIVATE flutter)
  target_link_libraries(mpv_player_hdr_output_test PRIVATE PkgConfig::GTK)
  target_link_libraries(mpv_player_hdr_output_test PRIVATE PkgConfig::MPV)
  target_link_libraries(mpv_player_hdr_output_test PRIVATE PkgConfig::EPOXY)
  target_link_libraries(mpv_player_hdr_output_test PRIVATE simdutf)
  target_link_libraries(mpv_player_hdr_output_test PRIVATE Threads::Threads)
  target_include_directories(mpv_player_hdr_output_test PRIVATE "${CMAKE_SOURCE_DIR}")
  target_include_directories(mpv_player_hdr_output_test PRIVATE "${CMAKE_SOURCE_DIR}/../shared/cpp")

  option(SATRA_MPV_LIFECYCLE_SANITIZERS
    "Enable ASan and UBSan for the focused mpv_player.cc tests" ON)
  if(SATRA_MPV_LIFECYCLE_SANITIZERS AND CMAKE_CXX_COMPILER_ID MATCHES "Clang|GNU")
    check_mpv_sanitizer_support(
      "-fsanitize=address,undefined" MPV_LIFECYCLE_SANITIZERS_SUPPORTED)
    if(MPV_LIFECYCLE_SANITIZERS_SUPPORTED)
      target_compile_options(mpv_player_lifecycle_test PRIVATE -fno-omit-frame-pointer -fsanitize=address,undefined)
      target_link_options(mpv_player_lifecycle_test PRIVATE -fsanitize=address,undefined)
      target_compile_options(mpv_player_hdr_output_test PRIVATE -fno-omit-frame-pointer -fsanitize=address,undefined)
      target_link_options(mpv_player_hdr_output_test PRIVATE -fsanitize=address,undefined)
    endif()
  endif()

  add_test(NAME mpv_player_lifecycle_test COMMAND mpv_player_lifecycle_test)
  set_tests_properties(mpv_player_lifecycle_test PROPERTIES TIMEOUT 30)
  add_test(NAME mpv_player_hdr_output_test COMMAND mpv_player_hdr_output_test)
  set_tests_properties(mpv_player_hdr_output_test PROPERTIES TIMEOUT 30)
endif()

option(SATRA_BUILD_MPV_PROPERTY_CONTRACT_TESTS
  "Build the focused desktop mpv property-result contract test" OFF)
option(SATRA_BUILD_MPV_RELIABILITY_TESTS
  "Build focused Linux HDR metadata, plane geometry and video params tests" OFF)
set(SATRA_MPV_RELIABILITY_SANITIZER "none" CACHE STRING
  "Sanitizer for focused mpv reliability tests: none, address, or thread")
set_property(CACHE SATRA_MPV_RELIABILITY_SANITIZER PROPERTY STRINGS none address thread)

function(apply_mpv_reliability_sanitizer TARGET)
  if(NOT CMAKE_CXX_COMPILER_ID MATCHES "Clang|GNU" OR
     SATRA_MPV_RELIABILITY_SANITIZER STREQUAL "none")
    return()
  endif()
  if(SATRA_MPV_RELIABILITY_SANITIZER STREQUAL "address")
    set(SANITIZER_FLAG "-fsanitize=address,undefined")
    set(SANITIZER_SUPPORT_VARIABLE MPV_RELIABILITY_ADDRESS_SANITIZER_SUPPORTED)
  elseif(SATRA_MPV_RELIABILITY_SANITIZER STREQUAL "thread")
    set(SANITIZER_FLAG "-fsanitize=thread")
    set(SANITIZER_SUPPORT_VARIABLE MPV_RELIABILITY_THREAD_SANITIZER_SUPPORTED)
  else()
    message(FATAL_ERROR "Unknown SATRA_MPV_RELIABILITY_SANITIZER value")
  endif()
  check_mpv_sanitizer_support("${SANITIZER_FLAG}" ${SANITIZER_SUPPORT_VARIABLE})
  if(NOT ${SANITIZER_SUPPORT_VARIABLE})
    message(WARNING
      "${SATRA_MPV_RELIABILITY_SANITIZER} sanitizer is unavailable; focused tests will be unsanitized")
    return()
  endif()
  target_compile_options(${TARGET} PRIVATE -fno-omit-frame-pointer ${SANITIZER_FLAG})
  target_link_options(${TARGET} PRIVATE ${SANITIZER_FLAG})
endfunction()

if(SATRA_BUILD_MPV_PROPERTY_CONTRACT_TESTS OR SATRA_BUILD_MPV_RELIABILITY_TESTS)
  find_package(Threads REQUIRED)
  add_executable(mpv_property_result_contract_test
    "../../shared/mpv/mpv_player_common_test.cpp"
  )
  apply_standard_settings(mpv_property_result_contract_test)
  target_compile_features(mpv_property_result_contract_test PRIVATE cxx_std_14)
  target_link_libraries(mpv_property_result_contract_test PRIVATE PkgConfig::MPV Threads::Threads)
  target_include_directories(mpv_property_result_contract_test PRIVATE "../../shared/mpv")
  apply_mpv_reliability_sanitizer(mpv_property_result_contract_test)
  add_test(NAME mpv_property_result_contract_test COMMAND mpv_property_result_contract_test)
endif()

if(SATRA_BUILD_MPV_RELIABILITY_TESTS)
  add_executable(preview_start_position_test "mpv/preview_start_position_test.cc")
  apply_standard_settings(preview_start_position_test)
  target_compile_features(preview_start_position_test PRIVATE cxx_std_14)
  target_link_libraries(preview_start_position_test PRIVATE PkgConfig::GTK PkgConfig::MPV)
  add_test(NAME preview_start_position_test COMMAND preview_start_position_test)

  add_executable(hdr_metadata_test
    "mpv/hdr_metadata_test.cc"
  )
  apply_standard_settings(hdr_metadata_test)
  target_compile_features(hdr_metadata_test PRIVATE cxx_std_14)
  target_include_directories(hdr_metadata_test PRIVATE "mpv")
  apply_mpv_reliability_sanitizer(hdr_metadata_test)
  add_test(NAME hdr_metadata_test COMMAND hdr_metadata_test)

  add_executable(plane_geometry_test
    "mpv/plane_geometry_test.cc"
  )
  apply_standard_settings(plane_geometry_test)
  target_compile_features(plane_geometry_test PRIVATE cxx_std_14)
  target_include_directories(plane_geometry_test PRIVATE "mpv")
  apply_mpv_reliability_sanitizer(plane_geometry_test)
  add_test(NAME plane_geometry_test COMMAND plane_geometry_test)

  # Unlike the other two pure headers, this one parses libmpv's own node type,
  # so it needs mpv's headers - and nothing else: the parse links no symbol.
  add_executable(video_params_test
    "mpv/video_params_test.cc"
  )
  apply_standard_settings(video_params_test)
  target_compile_features(video_params_test PRIVATE cxx_std_14)
  target_include_directories(video_params_test PRIVATE "mpv")
  target_link_libraries(video_params_test PRIVATE PkgConfig::MPV)
  apply_mpv_reliability_sanitizer(video_params_test)
  add_test(NAME video_params_test COMMAND video_params_test)

  # The video plane's render worker (issue #2057). GLib for the completion
  # context, Threads for the worker; no GL, no Wayland - jobs are opaque.
  add_executable(plane_render_executor_test
    "mpv/plane_render_executor.cc"
    "mpv/plane_render_executor_test.cc"
  )
  apply_standard_settings(plane_render_executor_test)
  target_compile_features(plane_render_executor_test PRIVATE cxx_std_14)
  target_include_directories(plane_render_executor_test PRIVATE "mpv")
  target_link_libraries(plane_render_executor_test PRIVATE PkgConfig::GTK Threads::Threads)
  apply_mpv_reliability_sanitizer(plane_render_executor_test)
  add_test(NAME plane_render_executor_test COMMAND plane_render_executor_test)
  if(SATRA_MPV_RELIABILITY_SANITIZER STREQUAL "thread")
    # GLib's futex-based GMutex is invisible to TSan; suppress reports that
    # originate inside libglib. Inert when the sanitizer probe fell back to an
    # unsanitized build. See mpv/tsan_suppressions.txt.
    set_tests_properties(plane_render_executor_test PROPERTIES ENVIRONMENT
      "TSAN_OPTIONS=suppressions=${CMAKE_CURRENT_SOURCE_DIR}/mpv/tsan_suppressions.txt")
  endif()
endif()
