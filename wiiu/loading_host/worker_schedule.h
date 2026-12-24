#pragma once

#include <stdbool.h>
#include <stdint.h>

enum {
   HORIZON_SCHEDULE_ROLE_STREAM = 0,
   HORIZON_SCHEDULE_ROLE_MESH = 1,
   HORIZON_SCHEDULE_ROLE_INTEGRATED_TICK = 2,
   HORIZON_SCHEDULE_ROLE_PROTO_SAVE = 3,
   HORIZON_SCHEDULE_ROLE_REGION_WRITE = 4,
   HORIZON_SCHEDULE_ROLE_MAIN = 5,
   HORIZON_SCHEDULE_ROLE_CHUNK_DECODE = 6,
};

/* Foreground profile owner. Emit captured rows after the hosted game drops. */
void horizon_worker_schedule_enable(bool enabled);
void horizon_worker_schedule_report(void);
bool horizon_worker_schedule_observe_enabled(void);
bool horizon_worker_schedule_nice_enabled(void);

/* Returns true only for background worker roles that may be demoted to
 * HORIZON_BACKGROUND_PRIORITY when gx2-worker-nice.disable is absent.
 * Deadline-critical roles (MAIN, INTEGRATED_TICK, REGION_WRITE) and invalid roles return false. */
bool horizon_worker_schedule_should_demote_role(uint32_t role);

/* Apply opt-in gx2-core-pin.enable affinity to the calling thread for `role`. */
void horizon_worker_schedule_pin_role(uint32_t role);

/* Same worker thread at begin/end. A zero ticket starts no observation. */
uint32_t horizon_worker_schedule_begin(uint32_t role, uint32_t worker);
void horizon_worker_schedule_end(uint32_t ticket);
