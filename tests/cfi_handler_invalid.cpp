/* Public LTO visibility is a record attribute, not a function-pointer API
 * attribute. */
#if defined(TEST_ELF_PUBLIC)
__attribute__((visibility("public"))) void public_api(void (*)());
#elif defined(TEST_FUNCTION)
[[clang::lto_visibility_public]] void public_api(void (*)());
#else
using PublicHandler [[clang::lto_visibility_public]] = void (*)();
#endif
