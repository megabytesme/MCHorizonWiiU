#include "pico_narrator.h"
#include "audio.h"
#include "picoapi.h"

#include <coreinit/core.h>
#include <coreinit/debug.h>
#include <coreinit/memdefaultheap.h>
#include <coreinit/thread.h>
#include <coreinit/time.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/stat.h>

extern const char *horizon_wiiu_app_root(void);

#define PICO_MEM_POOL_BYTES (2560u * 1024u) /* 2.5 MiB working pool in MEM2 */
#define PICO_VOICE_NAME     "HorizonEnGB"
#define PICO_CHUNK_SAMPLES  128u            /* 8 ms @ 16,000 Hz */

static void *s_pico_mem = NULL;
static pico_System s_pico_sys = NULL;
static pico_Resource s_pico_ta = NULL;
static pico_Resource s_pico_sg = NULL;
static pico_Engine s_pico_eng = NULL;
static bool s_pico_failed = false;

static bool file_exists_nonempty(const char *path)
{
   struct stat st;
   return path && stat(path, &st) == 0 && S_ISREG(st.st_mode) && st.st_size > 0;
}

static bool resolve_lingware_paths(char *ta_out, size_t ta_cap, char *sg_out, size_t sg_cap)
{
   const char *root = horizon_wiiu_app_root();
   const char *candidates[3] = {
      root,
      "/vol/external01/wiiu/apps/MCHorizonWiiU",
      NULL
   };
   for (size_t i = 0; i < 2; ++i) {
      if (!candidates[i] || !candidates[i][0]) continue;
      snprintf(ta_out, ta_cap, "%.300s/resources/tts/en-GB/en-GB_ta.bin", candidates[i]);
      snprintf(sg_out, sg_cap, "%.300s/resources/tts/en-GB/en-GB_kh0_sg.bin", candidates[i]);
      if (file_exists_nonempty(ta_out) && file_exists_nonempty(sg_out)) {
         return true;
      }
   }
   snprintf(ta_out, ta_cap, "/vol/content/tts/en-GB/en-GB_ta.bin");
   snprintf(sg_out, sg_cap, "/vol/content/tts/en-GB/en-GB_kh0_sg.bin");
   return file_exists_nonempty(ta_out) && file_exists_nonempty(sg_out);
}

void horizon_wiiu_pico_shutdown(void)
{
   if (s_pico_eng) {
      pico_disposeEngine(s_pico_sys, &s_pico_eng);
      s_pico_eng = NULL;
   }
   if (s_pico_sys) {
      if (s_pico_sg) {
         pico_unloadResource(s_pico_sys, &s_pico_sg);
         s_pico_sg = NULL;
      }
      if (s_pico_ta) {
         pico_unloadResource(s_pico_sys, &s_pico_ta);
         s_pico_ta = NULL;
      }
      pico_terminate(&s_pico_sys);
      s_pico_sys = NULL;
   }
   if (s_pico_mem) {
      MEMFreeToDefaultHeap(s_pico_mem);
      s_pico_mem = NULL;
   }
}

int32_t horizon_wiiu_pico_init(void)
{
   if (s_pico_eng) return 0;
   if (s_pico_failed) return -1;

   /* Keep narrator synthesis off Core 1 (main GX2 UI/render thread). */
   OSThread *cur = OSGetCurrentThread();
   if (cur) {
      OSSetThreadAffinity(cur, OS_THREAD_ATTRIB_AFFINITY_CPU0 | OS_THREAD_ATTRIB_AFFINITY_CPU2);
      OSYieldThread();
   }

   char ta_path[384];
   char sg_path[384];
   if (!resolve_lingware_paths(ta_path, sizeof(ta_path), sg_path, sizeof(sg_path))) {
      OSReport("Horizon narrator(picotts en-GB): lingware missing (expected resources/tts/en-GB/en-GB_{ta,kh0_sg}.bin); narrator inactive\n");
      s_pico_failed = true;
      return -1;
   }

   s_pico_mem = MEMAllocFromDefaultHeapEx(PICO_MEM_POOL_BYTES, 64);
   if (!s_pico_mem) {
      OSReport("Horizon narrator(picotts en-GB): MEM2 pool alloc failed (%u B)\n",
               (unsigned)PICO_MEM_POOL_BYTES);
      s_pico_failed = true;
      return -2;
   }

   pico_Status st = pico_initialize(s_pico_mem, PICO_MEM_POOL_BYTES, &s_pico_sys);
   if (st != PICO_OK || !s_pico_sys) {
      OSReport("Horizon narrator(picotts en-GB): pico_initialize failed (%d)\n", (int)st);
      horizon_wiiu_pico_shutdown();
      s_pico_failed = true;
      return -3;
   }

   st = pico_loadResource(s_pico_sys, (const pico_Char *)ta_path, &s_pico_ta);
   if (st != PICO_OK || !s_pico_ta) {
      OSReport("Horizon narrator(picotts en-GB): failed to load %s (%d)\n", ta_path, (int)st);
      horizon_wiiu_pico_shutdown();
      s_pico_failed = true;
      return -4;
   }

   st = pico_loadResource(s_pico_sys, (const pico_Char *)sg_path, &s_pico_sg);
   if (st != PICO_OK || !s_pico_sg) {
      OSReport("Horizon narrator(picotts en-GB): failed to load %s (%d)\n", sg_path, (int)st);
      horizon_wiiu_pico_shutdown();
      s_pico_failed = true;
      return -5;
   }

   pico_Char ta_name[256] = { 0 };
   pico_Char sg_name[256] = { 0 };
   pico_getResourceName(s_pico_sys, s_pico_ta, (char *)ta_name);
   pico_getResourceName(s_pico_sys, s_pico_sg, (char *)sg_name);

   st = pico_createVoiceDefinition(s_pico_sys, (const pico_Char *)PICO_VOICE_NAME);
   if (st == PICO_OK) {
      st = pico_addResourceToVoiceDefinition(s_pico_sys, (const pico_Char *)PICO_VOICE_NAME, ta_name);
   }
   if (st == PICO_OK) {
      st = pico_addResourceToVoiceDefinition(s_pico_sys, (const pico_Char *)PICO_VOICE_NAME, sg_name);
   }
   if (st == PICO_OK) {
      st = pico_newEngine(s_pico_sys, (const pico_Char *)PICO_VOICE_NAME, &s_pico_eng);
   }
   if (st != PICO_OK || !s_pico_eng) {
      OSReport("Horizon narrator(picotts en-GB): pico_newEngine failed (%d)\n", (int)st);
      horizon_wiiu_pico_shutdown();
      s_pico_failed = true;
      return -6;
   }

   OSReport("Horizon narrator(picotts en-GB): initialized on core=%u (pool=%u KiB, ta=%s)\n",
            (unsigned)OSGetCoreId(), (unsigned)(PICO_MEM_POOL_BYTES / 1024u), ta_path);
   return 0;
}

static bool is_cancelled(const volatile uint32_t *cancel_gen, uint32_t expected_gen)
{
   return cancel_gen && __atomic_load_n(cancel_gen, __ATOMIC_ACQUIRE) != expected_gen;
}

uint32_t horizon_wiiu_pico_speak(
   const char *utf8_text,
   float volume,
   const volatile uint32_t *cancel_gen,
   uint32_t expected_gen)
{
   if (!utf8_text || !utf8_text[0]) return 0;
   if (!s_pico_eng && horizon_wiiu_pico_init() != 0) return 0;
   if (is_cancelled(cancel_gen, expected_gen)) return 0;

   float vol = volume;
   if (vol < 0.0f) vol = 0.0f;
   if (vol > 1.0f) vol = 1.0f;

   /* Include trailing NUL terminator so PicoTTS flushes the final phrase. */
   size_t remaining = strlen(utf8_text) + 1u;
   const pico_Char *cursor = (const pico_Char *)utf8_text;
   int16_t pcm[PICO_CHUNK_SAMPLES];
   uint32_t total_samples = 0;
   int32_t peak_abs = 0;

   while (remaining > 0) {
      if (is_cancelled(cancel_gen, expected_gen)) {
         horizon_wiiu_narrator_clear();
         pico_resetEngine(s_pico_eng, PICO_RESET_SOFT);
         return total_samples;
      }

      pico_Int16 to_send = (remaining > 32767u) ? 32767 : (pico_Int16)remaining;
      pico_Int16 sent = 0;
      pico_Status put_st = pico_putTextUtf8(s_pico_eng, cursor, to_send, &sent);
      if (put_st != PICO_OK) {
         pico_resetEngine(s_pico_eng, PICO_RESET_SOFT);
         break;
      }
      if (sent <= 0) break;
      cursor += (size_t)sent;
      remaining -= (size_t)sent;

      for (;;) {
         if (is_cancelled(cancel_gen, expected_gen)) {
            horizon_wiiu_narrator_clear();
            pico_resetEngine(s_pico_eng, PICO_RESET_SOFT);
            return total_samples;
         }

         pico_Int16 got_bytes = 0;
         pico_Int16 data_type = 0;
         pico_Status get_st = pico_getData(
            s_pico_eng, pcm, (pico_Int16)sizeof(pcm), &got_bytes, &data_type);

         if (got_bytes > 0) {
            uint32_t samples = (uint32_t)got_bytes / 2u;
            for (uint32_t i = 0; i < samples; ++i) {
               int32_t a = pcm[i] < 0 ? -(int32_t)pcm[i] : (int32_t)pcm[i];
               if (a > peak_abs) peak_abs = a;
            }
            uint32_t offset = 0;
            while (offset < samples) {
               if (is_cancelled(cancel_gen, expected_gen)) {
                  horizon_wiiu_narrator_clear();
                  pico_resetEngine(s_pico_eng, PICO_RESET_SOFT);
                  return total_samples;
               }
               uint32_t pushed = horizon_wiiu_narrator_push_pcm(
                  pcm + offset, samples - offset, vol);
               offset += pushed;
               total_samples += pushed;
               if (offset < samples) {
                  OSSleepTicks(OSMillisecondsToTicks(4));
               }
            }
         }

         if (get_st == PICO_STEP_IDLE) {
            break;
         }
         if (get_st != PICO_STEP_BUSY) {
            pico_resetEngine(s_pico_eng, PICO_RESET_SOFT);
            break;
         }
      }
   }

   OSReport("Horizon narrator(picotts en-GB): spoke %u samples (peak=%d, vol=%.2f) for \"%.48s\"\n",
            (unsigned)total_samples, (int)peak_abs, (double)vol, utf8_text);
   return total_samples;
}
