#include "vpad_bridge.h"
#include <stddef.h>
#include <stdio.h>
#include <string.h>
#include <coreinit/debug.h>
#include <padscore/kpad.h>
#include <padscore/wpad.h>
#include <vpad/input.h>
#include "swkbd_bridge.h"

static int32_t swkbd_input_occupied;
static int32_t trace_first_poll = 1;
static int32_t have_button_baseline;
static uint32_t last_button_hold;
static int32_t button_proc_mode_initialized;
static int32_t button_proc_mode_tight;
static uint8_t gamepad_connected = 1;
static uint8_t kpad_initialized;
static HorizonWiiuControllerSnapshot controller_snapshot = {
   .active_slot = HORIZON_WIIU_SLOT_NONE,
};
typedef struct RumbleSlotState {
   uint8_t active;
   uint8_t motor_on;
   uint8_t duty_step;
   uint8_t duty_threshold;
   uint32_t remaining_ms;
} RumbleSlotState;
static RumbleSlotState rumble_slots[1 + HORIZON_WIIU_KPAD_CHANNELS];
#ifdef HORIZON_WIIU_TRACE_VPAD_INPUT
static int32_t trace_have_last_input;
static uint32_t trace_last_hold;
static int32_t trace_last_touched;
static uint16_t trace_last_touch_validity;
#endif
#ifdef HORIZON_WIIU_TRACE_SWKBD
static uint32_t trace_swkbd_vpad_calls;
#endif

static void
update_swkbd(const VPADStatus *status, int32_t trace)
{
   if (status == NULL) {
      if (trace) OSReport("Horizon Cafe input trace: swkbd IsOpen begin\n");
      int32_t open = horizon_swkbd_is_open();
      if (trace) OSReport("Horizon Cafe input trace: swkbd IsOpen complete\n");
      swkbd_input_occupied = open != 0;
      return;
   }

   if (trace) OSReport("Horizon Cafe input trace: swkbd Calc begin\n");
   int32_t result = horizon_swkbd_calc(status);
   if (trace) OSReport("Horizon Cafe input trace: swkbd Calc complete\n");
   if (result != 0) {
      swkbd_input_occupied = 1;
      return;
   }
   if (trace) OSReport("Horizon Cafe input trace: swkbd IsOpen begin\n");
   int32_t open = horizon_swkbd_is_open();
   if (trace) OSReport("Horizon Cafe input trace: swkbd IsOpen complete\n");
   swkbd_input_occupied = open != 0;
}

int32_t
horizon_wiiu_swkbd_input_occupied(void)
{
   return swkbd_input_occupied;
}

int32_t
horizon_wiiu_vpad_read(HorizonVpadBatch *batch)
{
   int32_t trace = trace_first_poll;
   trace_first_poll = 0;

#ifdef HORIZON_WIIU_TRACE_SWKBD
   uint32_t swkbd_vpad_call = 0;
   int32_t trace_swkbd_vpad = 0;
   if (horizon_swkbd_is_open() != 0) {
      swkbd_vpad_call = ++trace_swkbd_vpad_calls;
      trace_swkbd_vpad = swkbd_vpad_call <= 96;
      if (trace_swkbd_vpad) {
         OSReport("Horizon Cafe SWKBD vpad=%u stage=VPADRead.begin\n",
                  (unsigned)swkbd_vpad_call);
      }
   }
#endif
   VPADStatus statuses[HORIZON_VPAD_SAMPLE_CAPACITY];
   VPADReadError error = VPAD_READ_SUCCESS;
   const int32_t swkbd_open = horizon_swkbd_is_open() != 0;
   const int32_t use_tight_mode = horizon_vpad_uses_tight_button_mode(
      swkbd_open, swkbd_input_occupied);
   if (!button_proc_mode_initialized || use_tight_mode != button_proc_mode_tight) {
      VPADSetButtonProcMode(VPAD_CHAN_0, use_tight_mode
         ? VPAD_BUTTON_PROC_MODE_TIGHT : VPAD_BUTTON_PROC_MODE_LOOSE);
      button_proc_mode_initialized = 1;
      button_proc_mode_tight = use_tight_mode;
   }
   if (trace) OSReport("Horizon Cafe input trace: VPADRead begin\n");
   int32_t count = VPADRead(VPAD_CHAN_0, statuses,
                            HORIZON_VPAD_SAMPLE_CAPACITY, &error);
   if (trace) {
      OSReport("Horizon Cafe input trace: VPADRead complete count=%d error=%d\n",
               count, (int32_t)error);
   }
#ifdef HORIZON_WIIU_TRACE_SWKBD
   if (trace_swkbd_vpad) {
      OSReport("Horizon Cafe SWKBD vpad=%u stage=VPADRead.returned count=%d error=%d\n",
               (unsigned)swkbd_vpad_call, count, (int32_t)error);
   }
#endif
   if (error != VPAD_READ_SUCCESS) {
      if (error == VPAD_READ_NO_SAMPLES || error == VPAD_READ_BUSY) {
         gamepad_connected = 1;
      } else {
         if (gamepad_connected) {
            gamepad_connected = 0;
            horizon_wiiu_rumble_stop_slot(HORIZON_WIIU_SLOT_GAMEPAD);
         }
      }
      update_swkbd(NULL, trace);
      return (int32_t)error;
   }
   gamepad_connected = 1;
   if (count <= 0) {
      update_swkbd(NULL, trace);
      return VPAD_READ_NO_SAMPLES;
   }
   /* WUT returns newest first; the shared history helper restores event order. */
   const VPADStatus *status = &statuses[0];
#ifdef HORIZON_WIIU_TRACE_VPAD_INPUT
   const int32_t touched = status->tpNormal.touched != 0;
   const int32_t input_changed = !trace_have_last_input ||
      status->hold != trace_last_hold || status->trigger != 0 || status->release != 0 ||
      touched != trace_last_touched ||
      (touched && status->tpNormal.validity != trace_last_touch_validity);
   if (input_changed) {
      OSReport("Horizon Cafe VPAD input: hold=%08x trigger=%08x release=%08x "
               "raw_touch=%u validity=%u x=%u y=%u\n",
               (unsigned)status->hold, (unsigned)status->trigger,
               (unsigned)status->release,
               (unsigned)status->tpNormal.touched,
               (unsigned)status->tpNormal.validity,
               (unsigned)status->tpNormal.x, (unsigned)status->tpNormal.y);
   }
   trace_last_hold = status->hold;
   trace_last_touched = touched;
   trace_last_touch_validity = status->tpNormal.validity;
   trace_have_last_input = 1;
#endif
   update_swkbd(status, trace);
   batch->transition_count = 0;
   HorizonVpadButtonSample button_samples[HORIZON_VPAD_SAMPLE_CAPACITY];
   for (int32_t i = 0; i < count; ++i) {
      button_samples[i].hold = statuses[i].hold;
      button_samples[i].trigger = statuses[i].trigger;
      button_samples[i].release = statuses[i].release;
   }
   batch->transition_count = horizon_vpad_collect_button_history(
      button_samples, (uint32_t)count, have_button_baseline ? last_button_hold : 0,
      batch->transitions, HORIZON_VPAD_HISTORY_CAPACITY);
   if (count > 0) {
      last_button_hold = statuses[0].hold;
      have_button_baseline = 1;
   }
   batch->latest.buttons = status->hold;
   batch->latest.left_x = status->leftStick.x;
   batch->latest.left_y = status->leftStick.y;
   batch->latest.right_x = status->rightStick.x;
   batch->latest.right_y = status->rightStick.y;
   batch->latest.touch_x = 0;
   batch->latest.touch_y = 0;
   batch->latest.touch_active = status->tpNormal.touched != 0;
   batch->latest.touch_valid = 0;
   if (status->tpNormal.touched != 0) {
      VPADTouchData calibrated;
      if (trace) OSReport("Horizon Cafe input trace: touch calibration begin\n");
      VPADGetTPCalibratedPointEx(VPAD_CHAN_0, VPAD_TP_1920X1080,
                                 &calibrated, &status->tpNormal);
      if (trace) OSReport("Horizon Cafe input trace: touch calibration complete\n");
      if (calibrated.validity == VPAD_VALID && calibrated.touched != 0 &&
          calibrated.x < 1920 && calibrated.y < 1080) {
         batch->latest.touch_x = calibrated.x;
         batch->latest.touch_y = calibrated.y;
         batch->latest.touch_valid = 1;
      }
   }
   if (trace) OSReport("Horizon Cafe input trace: VPAD sample conversion complete\n");
   return 1;
}

static uint8_t
kpad_kind_from_ext(WPADExtensionType ext, uint8_t chan, char *out_name, size_t cap)
{
   unsigned ch = (unsigned)(chan + 1u);
   switch (ext) {
      case WPAD_EXT_PRO_CONTROLLER:
         snprintf(out_name, cap, "Wii U Pro Controller (Ch %u)", ch);
         return HORIZON_WIIU_CONTROLLER_PRO_CONTROLLER;
      case WPAD_EXT_CORE:
         snprintf(out_name, cap, "Wii Remote (Ch %u)", ch);
         return HORIZON_WIIU_CONTROLLER_WIIMOTE;
      case WPAD_EXT_MPLUS:
         snprintf(out_name, cap, "Wii Remote Plus (Ch %u)", ch);
         return HORIZON_WIIU_CONTROLLER_WIIMOTE;
      case WPAD_EXT_NUNCHUK:
         snprintf(out_name, cap, "Wii Remote + Nunchuk (Ch %u)", ch);
         return HORIZON_WIIU_CONTROLLER_WIIMOTE_NUNCHUK;
      case WPAD_EXT_MPLUS_NUNCHUK:
         snprintf(out_name, cap, "Wii Remote Plus + Nunchuk (Ch %u)", ch);
         return HORIZON_WIIU_CONTROLLER_WIIMOTE_NUNCHUK;
      case WPAD_EXT_CLASSIC:
      case WPAD_EXT_MPLUS_CLASSIC:
         snprintf(out_name, cap, "Classic Controller (Ch %u)", ch);
         return HORIZON_WIIU_CONTROLLER_CLASSIC_CONTROLLER;
      default:
         snprintf(out_name, cap, "Wii Controller (Ch %u)", ch);
         return HORIZON_WIIU_CONTROLLER_OTHER;
   }
}

static void
stop_hardware_motor(uint8_t slot)
{
   if (slot == HORIZON_WIIU_SLOT_GAMEPAD) {
      VPADStopMotor(VPAD_CHAN_0);
   } else if (slot >= 1 && slot <= HORIZON_WIIU_KPAD_CHANNELS) {
      WPADControlMotor((WPADChan)(slot - 1), 0);
   }
}

void
horizon_wiiu_rumble_stop_slot(uint8_t slot)
{
   if (slot > HORIZON_WIIU_KPAD_CHANNELS) {
      return;
   }
   RumbleSlotState *st = &rumble_slots[slot];
   if (st->active || st->motor_on) {
      stop_hardware_motor(slot);
   }
   memset(st, 0, sizeof(*st));
}

void
horizon_wiiu_rumble_stop_all(void)
{
   for (uint8_t slot = 0; slot <= HORIZON_WIIU_KPAD_CHANNELS; ++slot) {
      stop_hardware_motor(slot);
      memset(&rumble_slots[slot], 0, sizeof(rumble_slots[slot]));
   }
}

static uint8_t
clamp_intensity_steps(float strong, float weak)
{
   float s = strong < 0.0f ? 0.0f : (strong > 1.0f ? 1.0f : strong);
   float w = weak < 0.0f ? 0.0f : (weak > 1.0f ? 1.0f : weak);
   float combined = s > (w * 0.7f) ? s : (w * 0.7f);
   if (combined <= 0.0f) {
      return 0;
   }
   uint32_t steps = (uint32_t)(combined * 8.0f + 0.5f);
   if (steps < 1u) steps = 1u;
   if (steps > 8u) steps = 8u;
   return (uint8_t)steps;
}

void
horizon_wiiu_rumble_play(uint8_t slot, float strong, float weak,
                         uint32_t duration_ms)
{
   if (slot > HORIZON_WIIU_KPAD_CHANNELS) {
      return;
   }
   uint8_t duty = clamp_intensity_steps(strong, weak);
   if (duty == 0 || duration_ms == 0) {
      horizon_wiiu_rumble_stop_slot(slot);
      return;
   }
   const HorizonWiiuControllerInfo *info =
      slot == HORIZON_WIIU_SLOT_GAMEPAD
         ? &controller_snapshot.gamepad
         : &controller_snapshot.kpad[slot - 1];
   if (!info->connected || !info->supports_rumble) {
      horizon_wiiu_rumble_stop_slot(slot);
      return;
   }
   uint32_t bounded = duration_ms > HORIZON_WIIU_MAX_RUMBLE_MS
                         ? HORIZON_WIIU_MAX_RUMBLE_MS
                         : duration_ms;
   RumbleSlotState *st = &rumble_slots[slot];
   st->active = 1;
   st->duty_step = 0;
   st->duty_threshold = duty;
   st->remaining_ms = bounded;
   if (slot == HORIZON_WIIU_SLOT_GAMEPAD) {
      uint8_t pattern[15] = {0};
      for (uint32_t bit = 0; bit < 120u; ++bit) {
         if ((bit % 8u) < duty) {
            pattern[bit >> 3] |= (uint8_t)(1u << (bit & 7u));
         }
      }
      VPADControlMotor(VPAD_CHAN_0, pattern, 120);
      st->motor_on = 1;
   } else {
      WPADControlMotor((WPADChan)(slot - 1), 1);
      st->motor_on = 1;
   }
}

void
horizon_wiiu_rumble_tick(uint32_t dt_ms)
{
   if (dt_ms == 0) {
      dt_ms = 16;
   }
   for (uint8_t slot = 0; slot <= HORIZON_WIIU_KPAD_CHANNELS; ++slot) {
      RumbleSlotState *st = &rumble_slots[slot];
      if (!st->active) {
         continue;
      }
      if (st->remaining_ms <= dt_ms) {
         horizon_wiiu_rumble_stop_slot(slot);
         continue;
      }
      st->remaining_ms -= dt_ms;
      if (slot >= 1 && st->duty_threshold < 8u) {
         st->duty_step = (uint8_t)((st->duty_step + 1u) & 7u);
         uint8_t want_on = st->duty_step < st->duty_threshold ? 1u : 0u;
         if (want_on != st->motor_on) {
            WPADControlMotor((WPADChan)(slot - 1), want_on);
            st->motor_on = want_on;
         }
      }
   }
}

void
horizon_wiiu_controllers_poll(HorizonWiiuControllerSnapshot *out)
{
   if (!kpad_initialized) {
      KPADInit();
      kpad_initialized = 1;
   }

   HorizonWiiuControllerSnapshot next = controller_snapshot;
   uint8_t changed = 0;

   /* GamePad (VPAD_CHAN_0) is distinct from KPAD channels 0..3. */
   HorizonWiiuControllerInfo gp = {0};
   gp.connected = gamepad_connected ? 1 : 0;
   gp.kind = gp.connected ? HORIZON_WIIU_CONTROLLER_GAMEPAD : HORIZON_WIIU_CONTROLLER_NONE;
   gp.channel = 0;
   gp.supports_rumble = gp.connected;
   if (gp.connected) {
      snprintf(gp.name, sizeof(gp.name), "Wii U GamePad");
   }
   gp.generation = controller_snapshot.gamepad.generation;
   if (gp.connected != controller_snapshot.gamepad.connected ||
       gp.kind != controller_snapshot.gamepad.kind) {
      gp.generation += 1u;
      changed = 1;
      if (!gp.connected) {
         horizon_wiiu_rumble_stop_slot(HORIZON_WIIU_SLOT_GAMEPAD);
      }
   }
   next.gamepad = gp;

   uint8_t first_kpad_slot = HORIZON_WIIU_SLOT_NONE;
   for (uint8_t ch = 0; ch < HORIZON_WIIU_KPAD_CHANNELS; ++ch) {
      WPADExtensionType ext = WPAD_EXT_NONE;
      int32_t probe = WPADProbe((WPADChan)ch, &ext);
      HorizonWiiuControllerInfo info = {0};
      info.channel = ch;
      info.generation = controller_snapshot.kpad[ch].generation;
      if (probe == WPAD_ERROR_NONE) {
         info.connected = 1;
         info.kind = kpad_kind_from_ext(ext, ch, info.name, sizeof(info.name));
         info.supports_rumble = 1;
         if (first_kpad_slot == HORIZON_WIIU_SLOT_NONE) {
            first_kpad_slot = (uint8_t)(ch + 1u);
         }
      } else {
         info.connected = 0;
         info.kind = HORIZON_WIIU_CONTROLLER_NONE;
         info.supports_rumble = 0;
      }
      if (info.connected != controller_snapshot.kpad[ch].connected ||
          info.kind != controller_snapshot.kpad[ch].kind ||
          strcmp(info.name, controller_snapshot.kpad[ch].name) != 0) {
         info.generation += 1u;
         changed = 1;
         horizon_wiiu_rumble_stop_slot((uint8_t)(ch + 1u));
      }
      next.kpad[ch] = info;
   }

   uint8_t next_active = gp.connected ? HORIZON_WIIU_SLOT_GAMEPAD : first_kpad_slot;
   if (next_active != controller_snapshot.active_slot) {
      if (controller_snapshot.active_slot != HORIZON_WIIU_SLOT_NONE) {
         horizon_wiiu_rumble_stop_slot(controller_snapshot.active_slot);
      }
      next.active_slot = next_active;
      changed = 1;
   }
   if (changed) {
      next.generation = controller_snapshot.generation + 1u;
   }
   controller_snapshot = next;
   if (out) {
      *out = controller_snapshot;
   }
}
