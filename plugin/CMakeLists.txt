cmake_minimum_required(VERSION 3.24)

# Deployment target and architecture have to be known before project() configures the compiler.
if(CMAKE_HOST_SYSTEM_NAME STREQUAL "Darwin")
  set(CMAKE_OSX_DEPLOYMENT_TARGET "15.5" CACHE STRING "Minimum macOS version; the game itself needs 15.5")
  set(CMAKE_OSX_ARCHITECTURES "arm64" CACHE STRING "The macOS game runs on Apple silicon only")
endif()

# The Windows build links the C runtime statically so the plugin adds no Visual C++
# redistributable requirement of its own, which matters under Proton.
set(CMAKE_MSVC_RUNTIME_LIBRARY "MultiThreaded$<$<CONFIG:Debug>:Debug>")

project(CyberCrossPlugin VERSION 0.1.0 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)
# The plugin exports its three entry points and nothing else.
set(CMAKE_CXX_VISIBILITY_PRESET hidden)
set(CMAKE_VISIBILITY_INLINES_HIDDEN ON)

if(WIN32 OR APPLE)
  set(_cc_default_plugin ON)
else()
  set(_cc_default_plugin OFF)
endif()
option(CYBERCROSS_BUILD_PLUGIN "Build the RED4ext plugin (needs the RED4ext SDK; Windows and macOS only)" ${_cc_default_plugin})
option(CYBERCROSS_PLUGIN_TESTS "Build the SDK-free tests against a stub core library (not on Windows)" OFF)

set(CYBERCROSS_SDK_DIR "" CACHE PATH "Use this RED4ext.SDK checkout instead of fetching the pinned one")
set(CYBERCROSS_CORE_INCLUDE_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../crates/cc-ffi/include" CACHE PATH
    "Directory that contains cybercross_core.h")
set(CYBERCROSS_CORE_LIBRARY "" CACHE FILEPATH "Built core library: installed next to the plugin, and used by the tests when given")
set(CYBERCROSS_SCRIPTS_DIR "${CMAKE_CURRENT_SOURCE_DIR}/../mod/scripts" CACHE PATH "Directory with the .reds files")

# The macOS launcher stages "<plugin folder>/Scripts" (capital S, checked with a case
# sensitive test), and the plugin hands the same folder to the Windows loader, so both
# sides read this one name.
set(CYBERCROSS_SCRIPTS_DIRNAME "Scripts")

# Pinned SDK revisions. Upstream for Windows, the macOS port (branch loader-2.5) for macOS.
set(CYBERCROSS_SDK_WINDOWS_URL "https://github.com/wopss/RED4ext.SDK.git")
set(CYBERCROSS_SDK_WINDOWS_REV "a34f0ad0a9e4f37cbe1fe001e4ff68c2949d0665")
set(CYBERCROSS_SDK_MACOS_URL "https://github.com/codeman101/RED4ext.SDK-macos.git")
set(CYBERCROSS_SDK_MACOS_REV "f10e2041b7660600a1d41ba24f95328e3028df01")

if(NOT EXISTS "${CYBERCROSS_CORE_INCLUDE_DIR}/cybercross_core.h")
  message(FATAL_ERROR "cybercross_core.h not found in ${CYBERCROSS_CORE_INCLUDE_DIR}")
endif()

# Code that does not touch the game: string helpers, the platform shim, the function
# table of the core library and the bridge the natives call.
add_library(cybercross_bridge STATIC
  src/bridge.cpp
  src/core_api.cpp
  src/log.cpp
  src/text.cpp
)
if(WIN32)
  target_sources(cybercross_bridge PRIVATE src/platform_win.cpp)
else()
  target_sources(cybercross_bridge PRIVATE src/platform_posix.cpp)
  target_link_libraries(cybercross_bridge PUBLIC ${CMAKE_DL_LIBS})
endif()
target_include_directories(cybercross_bridge PUBLIC src "${CYBERCROSS_CORE_INCLUDE_DIR}")
target_compile_features(cybercross_bridge PUBLIC cxx_std_20)
if(MSVC)
  target_compile_options(cybercross_bridge PRIVATE /W4 /utf-8 /permissive-)
else()
  target_compile_options(cybercross_bridge PRIVATE -Wall -Wextra)
endif()

if(CYBERCROSS_PLUGIN_TESTS)
  if(WIN32)
    message(FATAL_ERROR "CYBERCROSS_PLUGIN_TESTS is for Linux and macOS")
  endif()
  enable_testing()

  set(_stub_dir "${CMAKE_CURRENT_BINARY_DIR}/stubs")
  # Variants of the stub core: a good one and three that each break one rule of the
  # loading sequence. The test finds them by file name.
  set(_stub_good "")
  set(_stub_badabi "STUB_ABI=99u")
  set(_stub_missing "STUB_OMIT_LOG=1")
  set(_stub_initfail "STUB_FAIL_INIT=1")
  foreach(_variant good badabi missing initfail)
    add_library(stub_${_variant} MODULE tests/stub_core.c)
    target_include_directories(stub_${_variant} PRIVATE "${CYBERCROSS_CORE_INCLUDE_DIR}")
    target_compile_definitions(stub_${_variant} PRIVATE ${_stub_${_variant}})
    set_target_properties(stub_${_variant} PROPERTIES
      PREFIX "lib" OUTPUT_NAME "stub_${_variant}" SUFFIX ".so"
      LIBRARY_OUTPUT_DIRECTORY "${_stub_dir}")
  endforeach()

  add_executable(bridge_test tests/bridge_test.cpp)
  target_link_libraries(bridge_test PRIVATE cybercross_bridge)
  add_dependencies(bridge_test stub_good stub_badabi stub_missing stub_initfail)
  add_test(NAME bridge_test COMMAND bridge_test "${_stub_dir}")
  add_test(NAME install_script
    COMMAND bash ${CMAKE_CURRENT_SOURCE_DIR}/tests/install_test.sh ${CMAKE_CURRENT_SOURCE_DIR}/../tools/install.sh)
  add_test(NAME natives_match_scripts
    COMMAND ${CMAKE_COMMAND}
      -DREDS=${CYBERCROSS_SCRIPTS_DIR}/Native.reds
      -DSRC=${CMAKE_CURRENT_SOURCE_DIR}/src/natives.cpp
      -P ${CMAKE_CURRENT_SOURCE_DIR}/tests/check_natives.cmake)

  # With a built core library at hand, the same bridge is also run against the real thing.
  if(CYBERCROSS_CORE_LIBRARY)
    if(NOT EXISTS "${CYBERCROSS_CORE_LIBRARY}")
      message(FATAL_ERROR "CYBERCROSS_CORE_LIBRARY does not exist: ${CYBERCROSS_CORE_LIBRARY}")
    endif()
    add_executable(core_test tests/core_test.cpp)
    target_link_libraries(core_test PRIVATE cybercross_bridge)
    set(_core_test_data "${CMAKE_CURRENT_BINARY_DIR}/core_test_data")
    file(MAKE_DIRECTORY "${_core_test_data}")
    add_test(NAME bridge_real_core COMMAND core_test "${CYBERCROSS_CORE_LIBRARY}" "${_core_test_data}")
  endif()
endif()

if(NOT CYBERCROSS_BUILD_PLUGIN)
  if(NOT CYBERCROSS_PLUGIN_TESTS)
    message(STATUS "CyberCross plugin: nothing to build here (the plugin targets Windows and macOS)")
  endif()
  return()
endif()

include(FetchContent)

if(APPLE)
  set(_sdk_url "${CYBERCROSS_SDK_MACOS_URL}")
  set(_sdk_rev "${CYBERCROSS_SDK_MACOS_REV}")
else()
  set(_sdk_url "${CYBERCROSS_SDK_WINDOWS_URL}")
  set(_sdk_rev "${CYBERCROSS_SDK_WINDOWS_REV}")
endif()

if(CYBERCROSS_SDK_DIR)
  set(FETCHCONTENT_SOURCE_DIR_RED4EXT_SDK "${CYBERCROSS_SDK_DIR}")
endif()
set(RED4EXT_HEADER_ONLY ON CACHE BOOL "" FORCE)
set(RED4EXT_INSTALL OFF CACHE BOOL "" FORCE)
set(RED4EXT_BUILD_EXAMPLES OFF CACHE BOOL "" FORCE)
FetchContent_Declare(red4ext_sdk GIT_REPOSITORY "${_sdk_url}" GIT_TAG "${_sdk_rev}")
FetchContent_MakeAvailable(red4ext_sdk)

add_library(CyberCross SHARED
  src/natives.cpp
  src/plugin.cpp
)
target_link_libraries(CyberCross PRIVATE cybercross_bridge RED4ext::SDK)
target_compile_definitions(CyberCross PRIVATE
  # The SDK's interface target only adds include paths; the inline implementations are
  # switched on by this macro.
  RED4EXT_HEADER_ONLY
  CYBERCROSS_SCRIPTS_DIRNAME="${CYBERCROSS_SCRIPTS_DIRNAME}"
  CYBERCROSS_VERSION_MAJOR=${CyberCrossPlugin_VERSION_MAJOR}
  CYBERCROSS_VERSION_MINOR=${CyberCrossPlugin_VERSION_MINOR}
  CYBERCROSS_VERSION_PATCH=${CyberCrossPlugin_VERSION_PATCH}
  CYBERCROSS_VERSION_STRING="${CyberCrossPlugin_VERSION}")
set_target_properties(CyberCross PROPERTIES
  OUTPUT_NAME "CyberCross"
  PREFIX ""
  CXX_VISIBILITY_PRESET hidden
  VISIBILITY_INLINES_HIDDEN ON)

if(MSVC)
  target_compile_definitions(CyberCross PRIVATE WIN32_LEAN_AND_MEAN NOMINMAX)
  target_compile_options(CyberCross PRIVATE /W3 /utf-8 /permissive-)
else()
  target_compile_options(CyberCross PRIVATE -Wall -Wextra)
endif()

if(APPLE)
  # The loader refuses unsigned code on Apple silicon; an ad-hoc signature is enough.
  add_custom_command(TARGET CyberCross POST_BUILD
    COMMAND codesign -f -s - "$<TARGET_FILE:CyberCross>"
    COMMENT "Signing CyberCross.dylib (ad hoc)"
    VERBATIM)
  set(_core_name "libcybercross_core.dylib")
else()
  set(_core_name "cybercross_core.dll")
endif()

# Install layout (see docs/ARCHITECTURE.md). Point CMAKE_INSTALL_PREFIX at
# <game>/red4ext/plugins to install straight into a game folder.
set(_plugin_dir "CyberCross")
install(TARGETS CyberCross
  RUNTIME DESTINATION "${_plugin_dir}"
  LIBRARY DESTINATION "${_plugin_dir}")
if(APPLE)
  # Installing can rewrite the install name and invalidate the build-time signature.
  install(CODE "
    execute_process(COMMAND codesign -f -s - \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${_plugin_dir}/CyberCross.dylib\")
  ")
endif()

if(CYBERCROSS_CORE_LIBRARY)
  if(NOT EXISTS "${CYBERCROSS_CORE_LIBRARY}")
    message(FATAL_ERROR "CYBERCROSS_CORE_LIBRARY does not exist: ${CYBERCROSS_CORE_LIBRARY}")
  endif()
  install(FILES "${CYBERCROSS_CORE_LIBRARY}" DESTINATION "${_plugin_dir}/lib" RENAME "${_core_name}")
  if(APPLE)
    # The library is opened by path, so its recorded name is only a label; replace the
    # build machine's path in it, then sign again because the change invalidates the
    # signature.
    install(CODE "
      execute_process(COMMAND install_name_tool -id \"@rpath/${_core_name}\" \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${_plugin_dir}/lib/${_core_name}\")
      execute_process(COMMAND codesign -f -s - \"\$ENV{DESTDIR}\${CMAKE_INSTALL_PREFIX}/${_plugin_dir}/lib/${_core_name}\")
    ")
  endif()
else()
  message(STATUS "CYBERCROSS_CORE_LIBRARY is not set: the install step will omit the core library")
endif()

if(IS_DIRECTORY "${CYBERCROSS_SCRIPTS_DIR}")
  install(DIRECTORY "${CYBERCROSS_SCRIPTS_DIR}/"
    DESTINATION "${_plugin_dir}/${CYBERCROSS_SCRIPTS_DIRNAME}"
    FILES_MATCHING PATTERN "*.reds")
else()
  message(WARNING "CYBERCROSS_SCRIPTS_DIR is not a directory: ${CYBERCROSS_SCRIPTS_DIR}")
endif()
