#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

/* Host unit test for horizon_wiiu_init_app_root / horizon_wiiu_app_root. */
static char s_app_root[256] = "/vol/external01/wiiu/apps/HorizonWiiU";

static bool ascii_ieq_prefix(const char *s, const char *prefix, size_t n) {
   for (size_t i = 0; i < n; ++i) {
      char a = s[i];
      char b = prefix[i];
      if (!a) return false;
      if (a >= 'A' && a <= 'Z') a = (char)(a + ('a' - 'A'));
      if (b >= 'A' && b <= 'Z') b = (char)(b + ('a' - 'A'));
      if (a != b) return false;
   }
   return true;
}

static void horizon_wiiu_init_app_root(const char *argv0) {
   static const char kNeedle[] = "/wiiu/apps/";
   static const char kBase[] = "/vol/external01/wiiu/apps/";
   const size_t needle_len = sizeof(kNeedle) - 1;
   const size_t base_len = sizeof(kBase) - 1;
   if (!argv0 || !argv0[0]) return;

   const char *found = NULL;
   for (const char *p = argv0; *p; ++p) {
      if (ascii_ieq_prefix(p, kNeedle, needle_len)) {
         found = p + needle_len;
      }
   }
   if (!found || !*found) return;

   size_t dir_len = 0;
   while (found[dir_len] && found[dir_len] != '/' && found[dir_len] != '\\') {
      ++dir_len;
   }
   if (dir_len == 0 || (dir_len == 1 && found[0] == '.') ||
       (dir_len == 2 && found[0] == '.' && found[1] == '.')) {
      return;
   }
   if (base_len + dir_len >= sizeof(s_app_root)) return;

   memcpy(s_app_root, kBase, base_len);
   memcpy(s_app_root + base_len, found, dir_len);
   s_app_root[base_len + dir_len] = '\0';
}

static const char *horizon_wiiu_app_root(void) {
   return s_app_root;
}

int main(void) {
   assert(strcmp(horizon_wiiu_app_root(), "/vol/external01/wiiu/apps/HorizonWiiU") == 0);

   horizon_wiiu_init_app_root(NULL);
   assert(strcmp(horizon_wiiu_app_root(), "/vol/external01/wiiu/apps/HorizonWiiU") == 0);

   horizon_wiiu_init_app_root("sd:/wiiu/apps/HorizonWiiUExperimental/HorizonWiiUExperimental.wuhb");
   assert(strcmp(horizon_wiiu_app_root(), "/vol/external01/wiiu/apps/HorizonWiiUExperimental") == 0);

   horizon_wiiu_init_app_root("fs:/vol/external01/WIIU/APPS/HorizonWiiU/HorizonWiiU.rpx");
   assert(strcmp(horizon_wiiu_app_root(), "/vol/external01/wiiu/apps/HorizonWiiU") == 0);

   /* Reject traversal */
   horizon_wiiu_init_app_root("sd:/wiiu/apps/../bad/app.wuhb");
   assert(strcmp(horizon_wiiu_app_root(), "/vol/external01/wiiu/apps/HorizonWiiU") == 0);

   puts("PASS_APP_ROOT_TEST");
   return 0;
}
