#pragma once
#include <stdint.h>

typedef struct OSThread {
   int32_t priority;
   uint32_t affinity;
} OSThread;

OSThread *OSGetCurrentThread(void);
int32_t OSGetThreadPriority(OSThread *thread);
int OSSetThreadPriority(OSThread *thread, int32_t priority);
uint32_t OSGetThreadAffinity(OSThread *thread);
int OSSetThreadAffinity(OSThread *thread, uint32_t affinity);
