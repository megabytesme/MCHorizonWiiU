cmake_minimum_required(VERSION 3.20)
project(horizon_wiiu_night_launcher C CXX)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)

find_program(CARGO_EXECUTABLE cargo REQUIRED)
find_program(CARGO_WIIU_EXECUTABLE cargo-wiiu REQUIRED)
find_program(PYTHON3_EXECUTABLE python3 REQUIRED)
find_program(POWERPC_AR_EXECUTABLE powerpc-eabi-ar REQUIRED)
find_program(POWERPC_NM_EXECUTABLE powerpc-eabi-nm REQUIRED)
find_program(POWERPC_OBJCOPY_EXECUTABLE powerpc-eabi-objcopy REQUIRED)
find_program(READRPL_EXECUTABLE readrpl REQUIRED)
find_program(ELF2RPL_EXECUTABLE elf2rpl REQUIRED)
find_program(WUHBTOOL_EXECUTABLE wuhbtool REQUIRED)

set(DEVKITPRO "$ENV{DEVKITPRO}" CACHE PATH "devkitPro installation")
if(NOT DEVKITPRO OR NOT IS_DIRECTORY "${DEVKITPRO}/wut")
   message(FATAL_ERROR "Set DEVKITPRO to an installed devkitPro tree containing wut/")
endif()
set(WUT_ROOT "${DEVKITPRO}/wut")
set(WUT_SPECS "${WUT_ROOT}/share/wut.specs")
set(WUT_LINKER_SCRIPT "${WUT_ROOT}/share/wut.ld")

set(HORIZON_WIIU_PREBUILT_STATICLIB "$ENV{HORIZON_WIIU_PREBUILT_STATICLIB}" CACHE FILEPATH
   "Prebuilt libhorizon_wiiu_night_launcher.a")
if(NOT HORIZON_WIIU_PREBUILT_STATICLIB OR NOT EXISTS "${HORIZON_WIIU_PREBUILT_STATICLIB}")
   message(FATAL_ERROR "Set HORIZON_WIIU_PREBUILT_STATICLIB to libhorizon_wiiu_night_launcher.a")
endif()

add_compile_options(-mcpu=750 -meabi -mhard-float -DESPRESSO -D__WIIU__ -D__WUT__)
include_directories(SYSTEM "${WUT_ROOT}/include")

# Use the exact hardware-proven WUT linker script that places crtend near .init
# and discards the 49 empty SHT_RPL_IMPORTS headers (avoiding physical CODE 160-2200).
set(LOCAL_WUT_DIR "${CMAKE_CURRENT_BINARY_DIR}/wut-link")
set(LOCAL_WUT_LINKER_SCRIPT "${LOCAL_WUT_DIR}/wut-startup-near.ld")
set(LOCAL_WUT_SPECS "${LOCAL_WUT_DIR}/wut-startup-near.specs")
file(MAKE_DIRECTORY "${LOCAL_WUT_DIR}")
execute_process(
   COMMAND "${CMAKE_COMMAND}"
      "-DWUT_LINKER_SCRIPT=${WUT_LINKER_SCRIPT}"
      "-DWUT_SPECS=${WUT_SPECS}"
      "-DOUTPUT_LINKER_SCRIPT=${LOCAL_WUT_LINKER_SCRIPT}"
      "-DOUTPUT_SPECS=${LOCAL_WUT_SPECS}"
      -P "${CMAKE_CURRENT_SOURCE_DIR}/../loading_app/cmake/prepare_wut_linker.cmake"
   RESULT_VARIABLE prepare_wut_result
   OUTPUT_VARIABLE prepare_wut_output
   ERROR_VARIABLE prepare_wut_error)
if(NOT prepare_wut_result STREQUAL "0")
   message(FATAL_ERROR "Could not derive WUT linker script:\n${prepare_wut_output}${prepare_wut_error}")
endif()

set(_wut_link_flags
   "-L${WUT_ROOT}/lib -L${DEVKITPRO}/portlibs/wiiu/lib -L${DEVKITPRO}/portlibs/ppc/lib ${CMAKE_EXE_LINKER_FLAGS}")
string(REGEX REPLACE "-specs=[^ \t]*wut\\.specs" "" _wut_link_flags "${_wut_link_flags}")
string(REPLACE "-specs=${LOCAL_WUT_SPECS}" "" _wut_link_flags "${_wut_link_flags}")
string(APPEND _wut_link_flags " -specs=${LOCAL_WUT_SPECS}")
set(CMAKE_EXE_LINKER_FLAGS "${_wut_link_flags}" CACHE STRING "Cafe WUT linker flags" FORCE)
set(CMAKE_EXE_LINKER_FLAGS "${_wut_link_flags}")

set(WUT_CRT0_OBJECT "${CMAKE_CURRENT_BINARY_DIR}/wut_crt0_rpx.o")
set(WUT_RUST_STATICLIB "${CMAKE_CURRENT_BINARY_DIR}/libhorizon_wiiu_night_wut.a")
add_custom_command(
   OUTPUT "${WUT_CRT0_OBJECT}" "${WUT_RUST_STATICLIB}"
   COMMAND "${CMAKE_COMMAND}" -E env
      "POWERPC_AR=${POWERPC_AR_EXECUTABLE}"
      "POWERPC_NM=${POWERPC_NM_EXECUTABLE}"
      "POWERPC_OBJCOPY=${POWERPC_OBJCOPY_EXECUTABLE}"
      bash "${CMAKE_CURRENT_SOURCE_DIR}/../bootstrap/prepare_wut_startup.sh"
      "${HORIZON_WIIU_PREBUILT_STATICLIB}" "${WUT_ROOT}/lib/libwut.a"
      "${WUT_RUST_STATICLIB}" "${WUT_CRT0_OBJECT}"
   DEPENDS "${HORIZON_WIIU_PREBUILT_STATICLIB}" "${WUT_ROOT}/lib/libwut.a"
      "${CMAKE_CURRENT_SOURCE_DIR}/../bootstrap/prepare_wut_startup.sh"
   VERBATIM)
set_source_files_properties("${WUT_CRT0_OBJECT}" PROPERTIES GENERATED TRUE EXTERNAL_OBJECT TRUE)
add_custom_target(horizon_wiiu_night_wut DEPENDS "${WUT_CRT0_OBJECT}" "${WUT_RUST_STATICLIB}")

add_library(horizon_wiiu_night_rustlib STATIC IMPORTED GLOBAL)
set_target_properties(horizon_wiiu_night_rustlib PROPERTIES IMPORTED_LOCATION "${WUT_RUST_STATICLIB}")

# Name target `horizon_wiiu_loading_app` so `wiiu/pregame/CMakeLists.txt` attaches
# the real Night GX2 UI + cafe_host.c + HORIZON_WIIU_HOSTED=1 automatically!
add_executable(horizon_wiiu_loading_app
   "${WUT_CRT0_OBJECT}"
   ../loading_app/memory.c
   ../platform/src/process_id.c
   ../platform/src/netconf_bridge.c
   ../platform/src/aroma_launch.c
   ../audio/audio.c
   ../loading_host/swkbd_bridge.cpp
   cafe_socket.c
   night_launcher_stubs.c)

add_subdirectory("${CMAKE_CURRENT_SOURCE_DIR}/../pregame" "${CMAKE_CURRENT_BINARY_DIR}/night")
target_compile_definitions(horizon_wiiu_loading_app PRIVATE HORIZON_WIIU_DEFAULT_APP_DIR="MCHorizonWiiU")
target_include_directories(horizon_wiiu_loading_app PRIVATE ../audio ../platform/src ../loading_host ../gx2_hud)
add_dependencies(horizon_wiiu_loading_app horizon_wiiu_night_wut)
target_link_options(horizon_wiiu_loading_app PRIVATE
   -mcpu=750 -meabi -mhard-float
   "-Wl,--wrap=_RNvNtCscY6WUuIVqxx_3std7process2id"
   "-Wl,--wrap=connect"
   "-Wl,--defsym=__end__=ADDR(.bss)+SIZEOF(.bss)")
target_link_libraries(horizon_wiiu_loading_app PRIVATE horizon_wiiu_night_rustlib)

set(PACKAGE_ELF "${CMAKE_CURRENT_BINARY_DIR}/MCHorizonWiiU.package.elf")
set(RELOCATION_NORMALIZER "${CMAKE_CURRENT_SOURCE_DIR}/../../tools/wiiu_normalize_rpl_relocations.py")
set(RPX "${CMAKE_CURRENT_BINARY_DIR}/MCHorizonWiiU.rpx")
set(WUHB "${CMAKE_CURRENT_BINARY_DIR}/MCHorizonWiiU.wuhb")
set(_boot_assets_dir "${CMAKE_CURRENT_SOURCE_DIR}/../assets/boot")
set(_wuhb_extra_args "--author=MCHorizonPorts")
if(EXISTS "${_boot_assets_dir}/iconTex.png")
   list(APPEND _wuhb_extra_args "--icon=${_boot_assets_dir}/iconTex.png")
endif()
if(EXISTS "${_boot_assets_dir}/bootTvTex.png")
   list(APPEND _wuhb_extra_args "--tv-image=${_boot_assets_dir}/bootTvTex.png")
endif()
if(EXISTS "${_boot_assets_dir}/bootDrcTex.png")
   list(APPEND _wuhb_extra_args "--drc-image=${_boot_assets_dir}/bootDrcTex.png")
endif()

add_custom_command(
   OUTPUT "${RPX}"
   COMMAND "${CMAKE_COMMAND}" -E copy "$<TARGET_FILE:horizon_wiiu_loading_app>" "${PACKAGE_ELF}"
   COMMAND "${POWERPC_OBJCOPY_EXECUTABLE}" --strip-debug --remove-section=.note.GNU-stack
      --redefine-sym __rplwrap_exit=exit "${PACKAGE_ELF}"
   COMMAND "${PYTHON3_EXECUTABLE}" "${RELOCATION_NORMALIZER}" "${PACKAGE_ELF}"
   COMMAND "${CMAKE_COMMAND}" "-DCARGO=${CARGO_EXECUTABLE}" "-DPACKAGE_ELF=${PACKAGE_ELF}"
      "-DREADRPL=${READRPL_EXECUTABLE}" "-DRPX=${RPX}"
      -P "${CMAKE_CURRENT_SOURCE_DIR}/../package_rpx.cmake"
   DEPENDS horizon_wiiu_loading_app "${CMAKE_CURRENT_SOURCE_DIR}/../package_rpx.cmake"
      "${CARGO_EXECUTABLE}" "${CARGO_WIIU_EXECUTABLE}" "${POWERPC_OBJCOPY_EXECUTABLE}"
      "${READRPL_EXECUTABLE}" "${RELOCATION_NORMALIZER}"
   VERBATIM)
set(UPDATER_CONTENT_DIR "${CMAKE_CURRENT_BINARY_DIR}/wuhb_content")
set(UPDATER_ELF "${CMAKE_CURRENT_BINARY_DIR}/updater.elf")
set(UPDATER_PACKAGE_ELF "${CMAKE_CURRENT_BINARY_DIR}/updater.package.elf")
set(UPDATER_RPX "${UPDATER_CONTENT_DIR}/updater.rpx")
add_custom_command(
   OUTPUT "${UPDATER_RPX}"
   COMMAND "${CMAKE_COMMAND}" -E make_directory "${UPDATER_CONTENT_DIR}"
   COMMAND "${CMAKE_C_COMPILER}" -Os -mcpu=750 -meabi -mhard-float -DESPRESSO -D__WIIU__ -D__WUT__
      -I "${WUT_ROOT}/include"
      "${WUT_CRT0_OBJECT}"
      "${CMAKE_CURRENT_SOURCE_DIR}/updater.c"
      "-specs=${LOCAL_WUT_SPECS}"
      "-Wl,--defsym=__end__=ADDR(.bss)+SIZEOF(.bss)"
      -L "${WUT_ROOT}/lib" -lwut -o "${UPDATER_ELF}"
   COMMAND "${CMAKE_COMMAND}" -E copy "${UPDATER_ELF}" "${UPDATER_PACKAGE_ELF}"
   COMMAND "${POWERPC_OBJCOPY_EXECUTABLE}" --strip-debug --remove-section=.note.GNU-stack
      --redefine-sym __rplwrap_exit=exit "${UPDATER_PACKAGE_ELF}"
   COMMAND "${PYTHON3_EXECUTABLE}" "${RELOCATION_NORMALIZER}" --allow-none "${UPDATER_PACKAGE_ELF}"
   COMMAND "${CMAKE_COMMAND}" "-DCARGO=${CARGO_EXECUTABLE}" "-DPACKAGE_ELF=${UPDATER_PACKAGE_ELF}"
      "-DREADRPL=${READRPL_EXECUTABLE}" "-DRPX=${UPDATER_RPX}"
      -P "${CMAKE_CURRENT_SOURCE_DIR}/../package_rpx.cmake"
   DEPENDS "${CMAKE_CURRENT_SOURCE_DIR}/updater.c" "${WUT_CRT0_OBJECT}"
      "${LOCAL_WUT_SPECS}" "${LOCAL_WUT_LINKER_SCRIPT}"
      "${RELOCATION_NORMALIZER}" "${CMAKE_CURRENT_SOURCE_DIR}/../package_rpx.cmake"
      "${CARGO_EXECUTABLE}" "${CARGO_WIIU_EXECUTABLE}"
      "${POWERPC_OBJCOPY_EXECUTABLE}" "${READRPL_EXECUTABLE}"
   VERBATIM)
set(PICO_LINGWARE_SRC "${CMAKE_CURRENT_SOURCE_DIR}/../../third_party/svox-picotts/lang")
set(PICO_LINGWARE_TA_DST "${UPDATER_CONTENT_DIR}/tts/en-GB/en-GB_ta.bin")
set(PICO_LINGWARE_SG_DST "${UPDATER_CONTENT_DIR}/tts/en-GB/en-GB_kh0_sg.bin")
add_custom_command(
   OUTPUT "${PICO_LINGWARE_TA_DST}" "${PICO_LINGWARE_SG_DST}"
   COMMAND "${CMAKE_COMMAND}" -E make_directory "${UPDATER_CONTENT_DIR}/tts/en-GB"
   COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${PICO_LINGWARE_SRC}/en-GB_ta.bin" "${PICO_LINGWARE_TA_DST}"
   COMMAND "${CMAKE_COMMAND}" -E copy_if_different "${PICO_LINGWARE_SRC}/en-GB_kh0_sg.bin" "${PICO_LINGWARE_SG_DST}"
   DEPENDS "${PICO_LINGWARE_SRC}/en-GB_ta.bin" "${PICO_LINGWARE_SRC}/en-GB_kh0_sg.bin"
   VERBATIM)
add_custom_command(
   OUTPUT "${WUHB}"
   COMMAND "${WUHBTOOL_EXECUTABLE}" "${RPX}" "${WUHB}" "--name=MCHorizonWiiU" "--short-name=MCHorizonWiiU"
      "--content=${UPDATER_CONTENT_DIR}" ${_wuhb_extra_args}
   DEPENDS "${RPX}" "${UPDATER_RPX}" "${PICO_LINGWARE_TA_DST}" "${PICO_LINGWARE_SG_DST}"
      "${WUHBTOOL_EXECUTABLE}" VERBATIM)
add_custom_target(horizon_wiiu_night_wuhb ALL DEPENDS "${WUHB}")
