#pragma once

#include "wpad.h"

typedef int32_t KPADChan;
typedef int32_t KPADError;

#define KPAD_ERROR_OK 0
#define KPAD_ERROR_NO_SAMPLES -1
#define KPAD_ERROR_BUSY -4
#define KPAD_ERROR_UNINITIALIZED -5

typedef struct KPADStatus {
   uint32_t hold;
   uint32_t trigger;
   uint32_t release;
   uint8_t extensionType;
   uint8_t error;
   uint8_t reserved[2];
} KPADStatus;

void KPADInit(void);
int32_t KPADReadEx(KPADChan chan, KPADStatus *data, uint32_t count, KPADError *error);
