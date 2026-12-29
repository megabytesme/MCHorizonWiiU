#pragma once

#include <stdint.h>

/* SVOX PicoTTS (en-GB, Apache-2.0) offline narrator bridge for CafeOS.
 * All calls run on the dedicated "Narrator" worker thread (Core 0 / Core 2). */
int32_t horizon_wiiu_pico_init(void);
uint32_t horizon_wiiu_pico_speak(
   const char *utf8_text,
   float volume,
   const volatile uint32_t *cancel_gen,
   uint32_t expected_gen);
void horizon_wiiu_pico_shutdown(void);
