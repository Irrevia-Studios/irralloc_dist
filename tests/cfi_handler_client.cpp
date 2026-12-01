#include <cassert>
#include <cstdlib>
using Handler = void (*)();
extern "C" {
void fixture_default_handler(Handler);
void fixture_lto_public_handler(Handler);
void fixture_external_handler(Handler);
void fixture_local_handler();
}
static unsigned calls;
static void application_handler() { ++calls; }
int main() {
  if (std::getenv("FIXTURE_HANDLER_DEFAULT"))
    fixture_default_handler(application_handler);
  else if (std::getenv("FIXTURE_HANDLER_LTO_PUBLIC"))
    fixture_lto_public_handler(application_handler);
  else if (std::getenv("FIXTURE_HANDLER_EXTERNAL"))
    fixture_external_handler(application_handler);
  else {
    fixture_local_handler();
    return 0;
  }
  assert(calls == 1);
}
