// Probe only: loads MailCraft's own language pack with its own settings file and translates.
#include <translate_kit/translate_kit.h>
#include <chrono>
#include <cstdio>
#include <fstream>
#include <string>
static long ms(std::chrono::steady_clock::time_point t) { return std::chrono::duration_cast<std::chrono::milliseconds>(std::chrono::steady_clock::now() - t).count(); }
int main(int argc, char** argv) {
  if (argc < 3) return 2;
  std::string d = std::string(argv[1]) + "/", m = d + "model.esen.intgemm.alphas.bin", v = d + "vocab.esen.spm", l = d + "lex.50.50.esen.s2t.bin", c = d + "config.intgemm8bitalpha.yml";
  const char* vs[] = {v.c_str(), v.c_str()};
  tk_context* k = nullptr; tk_model* model = nullptr;
  auto t = std::chrono::steady_clock::now();
  if (tk_init(&k)) { std::printf("init: %s\n", tk_last_error()); return 1; }
  tk_model_spec s{"es", "en", m.c_str(), vs, 2, l.c_str(), c.c_str(), 1};
  if (tk_load_model(k, &s, &model)) { std::printf("load: %s\n", tk_last_error()); return 1; }
  std::printf("loaded in %ld ms\n", ms(t));
  for (int i = 2; i < argc; ++i) {
    tk_translation_result r{}; t = std::chrono::steady_clock::now();
    if (tk_translate(model, argv[i], argv[i][0] == '<', &r)) { std::printf("translate: %s\n", tk_last_error()); return 1; }
    std::printf("%ld ms: %s\n", ms(t), r.text); tk_translation_result_free(&r);
  }
  std::ifstream f("/proc/self/status"); for (std::string line; std::getline(f, line);) if (line.rfind("VmHWM", 0) == 0) std::printf("%s\n", line.c_str());
  tk_model_close(model); tk_shutdown(k); return 0;
}
