/* Distinguish ELF default visibility from Clang's public LTO type visibility.
 */
using Handler = void (*)();
extern "C" {
__attribute__((visibility("default"))) void fixture_default_handler(Handler);
__attribute__((visibility("default"))) void fixture_lto_public_handler(Handler);
__attribute__((visibility("default"))) void fixture_external_handler(Handler);
__attribute__((visibility("default"))) void fixture_local_handler();
}
static void local_handler() {}
struct [[clang::lto_visibility_public]] PublicHandlerAPI {
  static void invoke(Handler);
};
void PublicHandlerAPI::invoke(Handler handler) { handler(); }
__attribute__((noinline)) void fixture_default_handler(Handler handler) {
  handler();
}
__attribute__((noinline)) void fixture_lto_public_handler(Handler handler) {
  PublicHandlerAPI::invoke(handler);
}
__attribute__((noinline, no_sanitize("cfi-icall", "function"))) void
fixture_external_handler(Handler handler) {
  handler();
}
void fixture_local_handler() { fixture_default_handler(local_handler); }
