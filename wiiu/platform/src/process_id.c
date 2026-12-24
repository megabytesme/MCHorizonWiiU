#include <stdint.h>
#include <coreinit/debug.h>

/* The Toolchain 1.0.0 Rust process::id entry point takes no arguments and
 * returns u32. CafeOS provides the current process identity through WUT. */
uint32_t __wrap__RNvNtCscY6WUuIVqxx_3std7process2id(void)
{
   return OSGetUPID();
}
