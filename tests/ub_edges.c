#include <assert.h>
#include <stdint.h>
#include <string.h>

uint64_t rust_read_word(const uint64_t *word);
void rust_copy_words(const uint64_t *source, uint64_t *destination);

int main(int argc, char **argv) {
  _Alignas(64) uint64_t words[4] = {17, 29, 0, 0};
  if (argc > 1 && strcmp(argv[1], "misaligned") == 0) {
    const unsigned char *bytes = (const unsigned char *)words;
    (void)rust_read_word((const uint64_t *)(bytes + 1));
    return 1;
  }
  if (argc > 1 && strcmp(argv[1], "overlap") == 0) {
    rust_copy_words(words, words + 1);
    return 1;
  }
  assert(rust_read_word(words) == 17);
  rust_copy_words(words, words + 2);
  assert(words[2] == 17 && words[3] == 29);
}
