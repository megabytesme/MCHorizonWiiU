foreach(required IN ITEMS WUT_LINKER_SCRIPT WUT_SPECS OUTPUT_LINKER_SCRIPT OUTPUT_SPECS)
   if(NOT DEFINED ${required})
      message(FATAL_ERROR "${required} is required")
   endif()
endforeach()
if(NOT EXISTS "${WUT_LINKER_SCRIPT}")
   message(FATAL_ERROR "Installed WUT linker script is missing: ${WUT_LINKER_SCRIPT}")
endif()
if(NOT EXISTS "${WUT_SPECS}")
   message(FATAL_ERROR "Installed WUT specs file is missing: ${WUT_SPECS}")
endif()

file(READ "${WUT_LINKER_SCRIPT}" linker_text)
file(READ "${WUT_SPECS}" specs_text)
string(REPLACE "\r\n" "\n" linker_text "${linker_text}")
string(REPLACE "\r\n" "\n" specs_text "${specs_text}")

# Validate the exact upstream layout before editing: the constructor-range fix
# depends on this one insertion point and must never silently produce a partial
# or duplicate linker script after a WUT update.
set(init_line "KEEP (*(SORT_NONE(.init)))")
string(FIND "${linker_text}" "${init_line}" init_position)
if(init_position LESS 0)
   message(FATAL_ERROR "Unexpected WUT linker script: missing ${init_line}")
endif()
string(LENGTH "${init_line}" init_length)
math(EXPR init_after "${init_position} + ${init_length}")
string(SUBSTRING "${linker_text}" ${init_after} -1 linker_remainder)
string(FIND "${linker_remainder}" "${init_line}" duplicate_init_position)
if(NOT duplicate_init_position LESS 0)
   message(FATAL_ERROR "Unexpected WUT linker script: multiple .init insertion points")
endif()
set(crtend_line "*crtend.o(.text .text.*)")
string(FIND "${linker_text}" "${crtend_line}" existing_crtend_position)
if(NOT existing_crtend_position LESS 0)
   message(FATAL_ERROR "Installed WUT linker script already contains the crtend placement")
endif()
string(REPLACE "${init_line}" "${init_line}\n      ${crtend_line}" local_linker_text "${linker_text}")

# Discard empty dummy SHT_RPL_IMPORTS sections forced in by WUT's KEEP(*(.fimport_*)).
# On physical Cafe OS (WUP-N-HASP 64 MiB code heap), keeping these 49 unused headers
# forces eager decompression of unused system RPLs (swkbd, erreula, nn_sl, nn_hpad, ...),
# triggering CODE 160-2200 at boot.
set(_horizon_empty_rpl_imports
   .fimport_avm .fimport_camera .fimport_dc .fimport_dmae .fimport_drmapp
   .fimport_erreula .fimport_h264 .fimport_lzma920 .fimport_mic .fimport_nfc
   .fimport_nn_acp .fimport_nn_act .fimport_nn_aoc .fimport_nn_boss
   .fimport_nn_ccr .fimport_nn_cmpt .fimport_nn_dlp .fimport_nn_ec
   .fimport_nn_fp .fimport_nn_hai .fimport_nn_hpad .fimport_nn_idbe
   .fimport_nn_ndm .fimport_nn_nfp .fimport_nn_nim .fimport_nn_olv
   .fimport_nn_pdm .fimport_nn_save .fimport_nn_sl .fimport_nn_spm
   .fimport_nn_uds .fimport_nn_vctl .fimport_nsysccr .fimport_nsysuhs
   .fimport_nsysuvd .fimport_ntag .fimport_swkbd .fimport_tcl .fimport_tve
   .fimport_uac_rpl .fimport_usb_mic .fimport_uvc .fimport_uvd
   .dimport_nn_act .dimport_nn_boss .dimport_nn_ec .dimport_nn_nim
   .dimport_nn_sl .dimport_nn_uds
)
set(_horizon_discard_imports "")
foreach(_imp IN LISTS _horizon_empty_rpl_imports)
   set(_imp_block "   ${_imp} ALIGN(16) : {\n      KEEP ( *(${_imp}) )\n      *(${_imp}.*)\n   } > loadmem\n")
   string(REPLACE "${_imp_block}" "" local_linker_text "${local_linker_text}")
   string(APPEND _horizon_discard_imports "      *(${_imp})\n      *(${_imp}.*)\n")
endforeach()
string(REPLACE
   "   /DISCARD/ : {\n"
   "   /DISCARD/ : {\n${_horizon_discard_imports}"
   local_linker_text
   "${local_linker_text}"
)

# The installed WUT specs must name the expected linker script exactly once;
# replace only that path while preserving its entry and all other link options.
set(wut_linker_token "-T %:getenv(DEVKITPRO /wut/share/wut.ld)")
string(FIND "${specs_text}" "${wut_linker_token}" specs_position)
if(specs_position LESS 0)
   message(FATAL_ERROR "Unexpected WUT specs file: missing ${wut_linker_token}")
endif()
string(LENGTH "${wut_linker_token}" specs_token_length)
math(EXPR specs_after "${specs_position} + ${specs_token_length}")
string(SUBSTRING "${specs_text}" ${specs_after} -1 specs_remainder)
string(FIND "${specs_remainder}" "${wut_linker_token}" duplicate_specs_position)
if(NOT duplicate_specs_position LESS 0)
   message(FATAL_ERROR "Unexpected WUT specs file: multiple linker-script references")
endif()
set(local_linker_token "-T ${OUTPUT_LINKER_SCRIPT}")
string(REPLACE "${wut_linker_token}" "${local_linker_token}" local_specs_text "${specs_text}")

get_filename_component(output_dir "${OUTPUT_LINKER_SCRIPT}" DIRECTORY)
file(MAKE_DIRECTORY "${output_dir}")
file(WRITE "${OUTPUT_LINKER_SCRIPT}" "${local_linker_text}")
file(WRITE "${OUTPUT_SPECS}" "${local_specs_text}")
