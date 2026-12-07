/* Host C test harness for Wii U KPAD multi-controller input bridge and per-slot rumble isolation. */
#include <assert.h>
#include <stdarg.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* ---- Minimal WUT stubs for host compilation ---- */
#define VPAD_CHAN_0 0
#define VPAD_TP_1920X1080 0
#define VPAD_VALID 0
typedef int32_t VPADChan;
typedef enum VPADReadError {
   VPAD_READ_SUCCESS = 0,
   VPAD_READ_NO_SAMPLES = -1,
   VPAD_READ_BUSY = -4,
   VPAD_READ_UNINITIALIZED = -5,
} VPADReadError;
typedef enum VPADButtonProcMode {
   VPAD_BUTTON_PROC_MODE_LOOSE = 0,
   VPAD_BUTTON_PROC_MODE_TIGHT = 1,
} VPADButtonProcMode;
typedef struct VPADVec2D { float x, y; } VPADVec2D;
typedef struct VPADTouchData { uint16_t x, y, touched, validity; } VPADTouchData;
typedef struct VPADStatus {
   uint32_t hold, trigger, release;
   VPADVec2D leftStick, rightStick;
   VPADTouchData tpNormal;
} VPADStatus;

typedef int32_t WPADChan;
typedef WPADChan KPADChan;
typedef enum WPADError { WPAD_ERROR_NONE = 0, WPAD_ERROR_NO_CONTROLLER = -1 } WPADError;
typedef enum WPADExtensionType {
   WPAD_EXT_CORE = 0,
   WPAD_EXT_NUNCHUK = 1,
   WPAD_EXT_CLASSIC = 2,
   WPAD_EXT_MPLUS = 5,
   WPAD_EXT_MPLUS_NUNCHUK = 6,
   WPAD_EXT_MPLUS_CLASSIC = 7,
   WPAD_EXT_PRO_CONTROLLER = 31,
} WPADExtensionType;
typedef enum KPADButtonProcMode {
   KPAD_BUTTON_PROC_MODE_LOOSE = 0,
   KPAD_BUTTON_PROC_MODE_TIGHT = 1,
} KPADButtonProcMode;
typedef enum KPADError {
   KPAD_ERROR_OK = 0,
   KPAD_ERROR_NO_SAMPLES = -1,
   KPAD_ERROR_INVALID_CONTROLLER = -2,
   KPAD_ERROR_BUSY = -4,
} KPADError;
typedef struct KPADVec2D { float x, y; } KPADVec2D;
typedef struct KPADStatus {
   uint32_t hold, trigger, release;
   uint8_t extensionType;
   struct { KPADVec2D stick; uint32_t hold, trigger, release; } nunchuk;
   struct {
      uint32_t hold, trigger, release;
      KPADVec2D leftStick, rightStick;
      float leftTrigger, rightTrigger;
   } classic;
   struct {
      uint32_t hold, trigger, release;
      KPADVec2D leftStick, rightStick;
   } pro;
} KPADStatus;

enum {
   WPAD_BUTTON_LEFT  = 0x0001,
   WPAD_BUTTON_RIGHT = 0x0002,
   WPAD_BUTTON_DOWN  = 0x0004,
   WPAD_BUTTON_UP    = 0x0008,
   WPAD_BUTTON_PLUS  = 0x0010,
   WPAD_BUTTON_2     = 0x0100,
   WPAD_BUTTON_1     = 0x0200,
   WPAD_BUTTON_B     = 0x0400,
   WPAD_BUTTON_A     = 0x0800,
   WPAD_BUTTON_MINUS = 0x1000,
   WPAD_BUTTON_Z     = 0x2000,
   WPAD_BUTTON_C     = 0x4000,
   WPAD_NUNCHUK_BUTTON_Z = 0x2000,
   WPAD_NUNCHUK_BUTTON_C = 0x4000,
   WPAD_CLASSIC_BUTTON_UP    = 0x00000001,
   WPAD_CLASSIC_BUTTON_LEFT  = 0x00000002,
   WPAD_CLASSIC_BUTTON_ZR    = 0x00000004,
   WPAD_CLASSIC_BUTTON_X     = 0x00000008,
   WPAD_CLASSIC_BUTTON_A     = 0x00000010,
   WPAD_CLASSIC_BUTTON_Y     = 0x00000020,
   WPAD_CLASSIC_BUTTON_B     = 0x00000040,
   WPAD_CLASSIC_BUTTON_ZL    = 0x00000080,
   WPAD_CLASSIC_BUTTON_R     = 0x00000200,
   WPAD_CLASSIC_BUTTON_PLUS  = 0x00000400,
   WPAD_CLASSIC_BUTTON_MINUS = 0x00001000,
   WPAD_CLASSIC_BUTTON_L     = 0x00002000,
   WPAD_CLASSIC_BUTTON_DOWN  = 0x00004000,
   WPAD_CLASSIC_BUTTON_RIGHT = 0x00008000,
   WPAD_PRO_BUTTON_UP      = 0x00000001,
   WPAD_PRO_BUTTON_LEFT    = 0x00000002,
   WPAD_PRO_BUTTON_ZR      = 0x00000004,
   WPAD_PRO_BUTTON_X       = 0x00000008,
   WPAD_PRO_BUTTON_A       = 0x00000010,
   WPAD_PRO_BUTTON_Y       = 0x00000020,
   WPAD_PRO_BUTTON_B       = 0x00000040,
   WPAD_PRO_BUTTON_ZL      = 0x00000080,
   WPAD_PRO_BUTTON_R       = 0x00000200,
   WPAD_PRO_BUTTON_PLUS    = 0x00000400,
   WPAD_PRO_BUTTON_MINUS   = 0x00001000,
   WPAD_PRO_BUTTON_L       = 0x00002000,
   WPAD_PRO_BUTTON_DOWN    = 0x00004000,
   WPAD_PRO_BUTTON_RIGHT   = 0x00008000,
   WPAD_PRO_BUTTON_STICK_R = 0x00010000,
   WPAD_PRO_BUTTON_STICK_L = 0x00020000,
};

static KPADStatus g_kpad_script[4][16];
static int32_t g_kpad_count[4];
static KPADError g_kpad_error[4] = {
   KPAD_ERROR_INVALID_CONTROLLER,
   KPAD_ERROR_INVALID_CONTROLLER,
   KPAD_ERROR_INVALID_CONTROLLER,
   KPAD_ERROR_INVALID_CONTROLLER,
};
static WPADExtensionType g_wpad_ext[4];
static int32_t g_wpad_probe_err[4] = { -1, -1, -1, -1 };
static int g_kpad_inits;
static int g_kpad_tight_sets[4];
static int g_vpad_motor_active;
static int g_wpad_motor_active[4];

void OSReport(const char *fmt, ...) { (void)fmt; }
int32_t horizon_swkbd_is_open(void) { return 0; }
int32_t horizon_swkbd_calc(const void *s) { (void)s; return 0; }
int32_t VPADRead(VPADChan c, VPADStatus *b, uint32_t n, VPADReadError *e) {
   (void)c; (void)b; (void)n; *e = VPAD_READ_NO_SAMPLES; return 0;
}
void VPADSetButtonProcMode(VPADChan c, VPADButtonProcMode m) { (void)c; (void)m; }
void VPADGetTPCalibratedPointEx(VPADChan c, int32_t r, VPADTouchData *o, const VPADTouchData *i) {
   (void)c; (void)r; *o = *i;
}
void VPADControlMotor(VPADChan c, uint8_t *p, uint8_t len) { (void)c; (void)p; (void)len; g_vpad_motor_active = 1; }
void VPADStopMotor(VPADChan c) { (void)c; g_vpad_motor_active = 0; }
void KPADInit(void) { ++g_kpad_inits; }
void KPADSetButtonProcMode(KPADChan c, KPADButtonProcMode m) {
   if (c >= 0 && c < 4 && m == KPAD_BUTTON_PROC_MODE_TIGHT) ++g_kpad_tight_sets[c];
}
int32_t KPADReadEx(KPADChan c, KPADStatus *data, uint32_t count, KPADError *err) {
   if (c < 0 || c >= 4) { *err = KPAD_ERROR_INVALID_CONTROLLER; return 0; }
   *err = g_kpad_error[c];
   if (*err != KPAD_ERROR_OK) return 0;
   int32_t n = g_kpad_count[c] < (int32_t)count ? g_kpad_count[c] : (int32_t)count;
   if (n > 0) memcpy(data, g_kpad_script[c], (size_t)n * sizeof(*data));
   return n;
}
int32_t WPADProbe(WPADChan c, WPADExtensionType *ext) {
   if (c < 0 || c >= 4) return WPAD_ERROR_NO_CONTROLLER;
   if (g_wpad_probe_err[c] == WPAD_ERROR_NONE && ext) *ext = g_wpad_ext[c];
   return g_wpad_probe_err[c];
}
void WPADControlMotor(WPADChan c, int32_t on) {
   if (c >= 0 && c < 4) g_wpad_motor_active[c] = on ? 1 : 0;
}

/* Pull in the real patched bridge implementation directly for white-box testing. */
#define _COREINIT_DEBUG_H
#define _PADSCORE_KPAD_H
#define _PADSCORE_WPAD_H
#define _VPAD_INPUT_H
#include "vpad_bridge_host_shim.c"

static int checks = 0;
#define CHECK(cond) do { assert(cond); ++checks; } while (0)

static void
test_pro_classic_nunchuk_core_channels_independent(void)
{
   /* Ch 0: Pro Controller with tight press/release/press history */
   memset(g_kpad_script[0], 0, sizeof(g_kpad_script[0]));
   g_kpad_script[0][2].extensionType = WPAD_EXT_PRO_CONTROLLER;
   g_kpad_script[0][2].pro.hold = WPAD_PRO_BUTTON_A;
   g_kpad_script[0][2].pro.trigger = WPAD_PRO_BUTTON_A;
   g_kpad_script[0][1].extensionType = WPAD_EXT_PRO_CONTROLLER;
   g_kpad_script[0][1].pro.hold = 0;
   g_kpad_script[0][1].pro.release = WPAD_PRO_BUTTON_A;
   g_kpad_script[0][0].extensionType = WPAD_EXT_PRO_CONTROLLER;
   g_kpad_script[0][0].pro.hold = WPAD_PRO_BUTTON_A | WPAD_PRO_BUTTON_ZL | WPAD_PRO_BUTTON_STICK_L;
   g_kpad_script[0][0].pro.trigger = WPAD_PRO_BUTTON_A | WPAD_PRO_BUTTON_ZL | WPAD_PRO_BUTTON_STICK_L;
   g_kpad_script[0][0].pro.leftStick.x = 0.75f;
   g_kpad_script[0][0].pro.leftStick.y = -0.25f;
   g_kpad_script[0][0].pro.rightStick.x = -0.5f;
   g_kpad_script[0][0].pro.rightStick.y = 0.5f;
   g_kpad_count[0] = 3;
   g_kpad_error[0] = KPAD_ERROR_OK;

   HorizonKpadBatch b0 = {0};
   CHECK(horizon_wiiu_kpad_read(0, &b0) == HORIZON_KPAD_READ_OK);
   CHECK(g_kpad_tight_sets[0] == 1);
   CHECK(b0.latest.connected == 1);
   CHECK(b0.latest.channel == 0);
   CHECK(b0.latest.kind == HORIZON_WIIU_CONTROLLER_PRO_CONTROLLER);
   CHECK(b0.latest.buttons == (HORIZON_KPAD_BTN_EAST | HORIZON_KPAD_BTN_ZL | HORIZON_KPAD_BTN_LEFT_STICK));
   CHECK(b0.latest.trigger_l == 1.0f && b0.latest.trigger_r == 0.0f);
   CHECK(b0.latest.left_x == 0.75f && b0.latest.right_y == 0.5f);
   CHECK(b0.transition_count == 3);
   CHECK(b0.transitions[0] == HORIZON_KPAD_BTN_EAST);
   CHECK(b0.transitions[1] == 0);
   CHECK(b0.transitions[2] == (HORIZON_KPAD_BTN_EAST | HORIZON_KPAD_BTN_ZL | HORIZON_KPAD_BTN_LEFT_STICK));

   /* Ch 1: Classic Controller with analog triggers */
   memset(g_kpad_script[1], 0, sizeof(g_kpad_script[1]));
   g_kpad_script[1][0].extensionType = WPAD_EXT_CLASSIC;
   g_kpad_script[1][0].classic.hold = WPAD_CLASSIC_BUTTON_B | WPAD_CLASSIC_BUTTON_PLUS;
   g_kpad_script[1][0].classic.trigger = WPAD_CLASSIC_BUTTON_B | WPAD_CLASSIC_BUTTON_PLUS;
   g_kpad_script[1][0].classic.leftStick.x = -0.4f;
   g_kpad_script[1][0].classic.rightTrigger = 0.65f;
   g_kpad_count[1] = 1;
   g_kpad_error[1] = KPAD_ERROR_OK;

   HorizonKpadBatch b1 = {0};
   CHECK(horizon_wiiu_kpad_read(1, &b1) == HORIZON_KPAD_READ_OK);
   CHECK(b1.latest.kind == HORIZON_WIIU_CONTROLLER_CLASSIC_CONTROLLER);
   CHECK(b1.latest.buttons == (HORIZON_KPAD_BTN_SOUTH | HORIZON_KPAD_BTN_START));
   CHECK(b1.latest.trigger_r > 0.64f && b1.latest.trigger_r < 0.66f);

   /* Ch 2: Wii Remote + Nunchuk */
   memset(g_kpad_script[2], 0, sizeof(g_kpad_script[2]));
   g_kpad_script[2][0].extensionType = WPAD_EXT_MPLUS_NUNCHUK;
   g_kpad_script[2][0].hold = WPAD_BUTTON_A;
   g_kpad_script[2][0].trigger = WPAD_BUTTON_A;
   g_kpad_script[2][0].nunchuk.hold = WPAD_NUNCHUK_BUTTON_Z | WPAD_NUNCHUK_BUTTON_C;
   g_kpad_script[2][0].nunchuk.trigger = WPAD_NUNCHUK_BUTTON_Z | WPAD_NUNCHUK_BUTTON_C;
   g_kpad_script[2][0].nunchuk.stick.y = 0.9f;
   g_kpad_count[2] = 1;
   g_kpad_error[2] = KPAD_ERROR_OK;

   HorizonKpadBatch b2 = {0};
   CHECK(horizon_wiiu_kpad_read(2, &b2) == HORIZON_KPAD_READ_OK);
   CHECK(b2.latest.kind == HORIZON_WIIU_CONTROLLER_WIIMOTE_NUNCHUK);
   CHECK(b2.latest.buttons == (HORIZON_KPAD_BTN_EAST | HORIZON_KPAD_BTN_ZL | HORIZON_KPAD_BTN_ZR));
   CHECK(b2.latest.left_y == 0.9f);
   CHECK(b2.latest.trigger_l == 1.0f && b2.latest.trigger_r == 1.0f);

   /* Ch 3: Sideways Wii Remote */
   memset(g_kpad_script[3], 0, sizeof(g_kpad_script[3]));
   g_kpad_script[3][0].extensionType = WPAD_EXT_CORE;
   g_kpad_script[3][0].hold = WPAD_BUTTON_2 | WPAD_BUTTON_RIGHT;
   g_kpad_script[3][0].trigger = WPAD_BUTTON_2 | WPAD_BUTTON_RIGHT;
   g_kpad_count[3] = 1;
   g_kpad_error[3] = KPAD_ERROR_OK;

   HorizonKpadBatch b3 = {0};
   CHECK(horizon_wiiu_kpad_read(3, &b3) == HORIZON_KPAD_READ_OK);
   CHECK(b3.latest.kind == HORIZON_WIIU_CONTROLLER_WIIMOTE);
   CHECK(b3.latest.buttons == (HORIZON_KPAD_BTN_SOUTH | HORIZON_KPAD_BTN_DPAD_UP));
}

static void
test_per_slot_rumble_and_disconnect_isolation(void)
{
   for (int i = 0; i < 4; ++i) {
      g_wpad_probe_err[i] = WPAD_ERROR_NONE;
      g_wpad_ext[i] = WPAD_EXT_PRO_CONTROLLER;
   }
   HorizonWiiuControllerSnapshot snap = {0};
   horizon_wiiu_controllers_poll(&snap);
   CHECK(snap.gamepad.connected == 1);
   CHECK(snap.kpad[0].connected == 1 && snap.kpad[3].connected == 1);

   /* Vibrate only KPAD ch 1 (slot 2) and GamePad (slot 0); verify others stay off. */
   horizon_wiiu_rumble_play(HORIZON_WIIU_SLOT_GAMEPAD, 1.0f, 0.0f, 200);
   horizon_wiiu_rumble_play(2, 1.0f, 0.0f, 200);
   CHECK(g_vpad_motor_active == 1);
   CHECK(g_wpad_motor_active[0] == 0);
   CHECK(g_wpad_motor_active[1] == 1);
   CHECK(g_wpad_motor_active[2] == 0);
   CHECK(g_wpad_motor_active[3] == 0);

   /* Disconnecting KPAD ch 1 stops ONLY ch 1's motor and preserves GamePad rumble. */
   g_kpad_error[1] = KPAD_ERROR_INVALID_CONTROLLER;
   HorizonKpadBatch b1 = {0};
   CHECK(horizon_wiiu_kpad_read(1, &b1) == HORIZON_KPAD_READ_DISCONNECTED);
   CHECK(g_wpad_motor_active[1] == 0);
   CHECK(g_vpad_motor_active == 1);

   /* Out-of-range channel is safely rejected. */
   CHECK(horizon_wiiu_kpad_read(4, &b1) == HORIZON_KPAD_READ_ERROR);
   horizon_wiiu_rumble_stop_all();
   CHECK(g_vpad_motor_active == 0);
}

int
main(void)
{
   test_pro_classic_nunchuk_core_channels_independent();
   test_per_slot_rumble_and_disconnect_isolation();
   printf("PASS: %d/%d kpad_bridge host checks passed\n", checks, checks);
   return 0;
}
