#pragma once

#include <stdint.h>

typedef int32_t WPADChan;
typedef uint32_t WPADExtensionType;

#define WPAD_CHAN_0 0
#define WPAD_CHAN_1 1
#define WPAD_CHAN_2 2
#define WPAD_CHAN_3 3

#define WPAD_ERROR_NONE 0
#define WPAD_ERROR_NO_CONTROLLER -1
#define WPAD_ERROR_BUSY -2

#define WPAD_EXT_CORE 0
#define WPAD_EXT_NUNCHUK 1
#define WPAD_EXT_CLASSIC 2
#define WPAD_EXT_MPLUS 5
#define WPAD_EXT_MPLUS_NUNCHUK 6
#define WPAD_EXT_MPLUS_CLASSIC 7
#define WPAD_EXT_PRO_CONTROLLER 31
#define WPAD_EXT_NONE 255

int32_t WPADProbe(WPADChan chan, WPADExtensionType *out_type);
void WPADControlMotor(WPADChan chan, int32_t motor_enabled);
