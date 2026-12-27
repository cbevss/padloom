// The few calls Padloom makes to whisper.cpp. Nothing that goes wrong in here gets out as an
// exception: Rust can't catch one.

#include "whisper.h"
#include "ggml.h"

#include <algorithm>
#include <atomic>
#include <chrono>
#include <cstdint>
#include <cstring>

#ifdef _WIN32
#define NOMINMAX
#include <windows.h>
#endif

extern "C" int padloom_prio;

namespace {

struct Ear {
    whisper_context * ctx;
    int threads;
};

// How far along it is, and whether to go on. Always asked on the thread that called.
typedef bool (*Going)(void * who, float part);
// A piece of a word, with its times in hundredths of a second. `at` is when it was made out, or
// less than 0.
typedef void (*Piece)(void * who, int sentence, float silent, const char * text, size_t length, int64_t from, int64_t to, int64_t at, float sure);

struct Watch {
    void * who;
    Going going;
    std::atomic<int> written{0};
    std::atomic<bool> stopped{false};
    // How many pieces there are likely to be.
    float likely;
    // Whether it has taken the sound in, and writes now.
    std::atomic<bool> writing{false};
    std::chrono::steady_clock::time_point asked{};

    // This comes up thousands of times a second, and is passed on some of them.
    bool stop() {
        const auto now = std::chrono::steady_clock::now();
        if (!stopped && now - asked > std::chrono::milliseconds(40)) {
            asked = now;
            const float part = writing ? 0.45f + 0.5f * std::min(1.0f, written / likely) : 0.1f;
            if (!going(who, part)) {
                stopped = true;
            }
        }
        return stopped;
    }
};

void quiet(ggml_log_level, const char *, void *) {}

} // namespace

extern "C" {

// `size` is 0 for the base model and 1 for the small one: which parts of it know when a word was
// said.
Ear * padloom_ear_open(const char * path, int size, int threads) {
    try {
        whisper_log_set(quiet, nullptr);
        whisper_context_params p = whisper_context_default_params();
        p.use_gpu = false;
        p.flash_attn = false;
        p.dtw_token_timestamps = true;
        p.dtw_aheads_preset = size == 0 ? WHISPER_AHEADS_BASE : WHISPER_AHEADS_SMALL;
        whisper_context * ctx = whisper_init_from_file_with_params(path, p);
        return ctx ? new Ear{ctx, threads} : nullptr;
    } catch (...) {
        return nullptr;
    }
}

void padloom_ear_close(Ear * ear) {
    if (ear) {
        whisper_free(ear->ctx);
        delete ear;
    }
}

// Whether its work gives way to everything else the PC does. For the thread that calls, which is
// the one that then listens, and those that help it.
void padloom_ear_give_way(bool on) {
    padloom_prio = on ? GGML_SCHED_PRIO_LOW : GGML_SCHED_PRIO_NORMAL;
#ifdef _WIN32
    SetThreadPriority(GetCurrentThread(), on ? THREAD_PRIORITY_BELOW_NORMAL : THREAD_PRIORITY_NORMAL);
#endif
}

int padloom_ear_tongues() {
    return whisper_lang_max_id() + 1;
}

const char * padloom_ear_tongue(int n) {
    return whisper_lang_str(n);
}

// How likely it is that each language is the one spoken.
bool padloom_ear_which(Ear * ear, const float * pcm, int length, float * odds) {
    try {
        return whisper_pcm_to_mel(ear->ctx, pcm, length, ear->threads) == 0 && whisper_lang_auto_detect(ear->ctx, 0, ear->threads, odds) >= 0;
    } catch (...) {
        return false;
    }
}

// 0 when it wrote, 1 when it was told to stop, and anything else when it couldn't.
int padloom_ear_hear(Ear * ear, const float * pcm, int length, const char * hint, const char * tongue, int beams, void * who, Going going, Piece piece) {
    try {
        Watch watch;
        watch.who = who;
        watch.going = going;
        watch.likely = std::max(8.0f, 4.0f * length / WHISPER_SAMPLE_RATE) * std::max(1, beams);

        whisper_full_params p = whisper_full_default_params(beams > 1 ? WHISPER_SAMPLING_BEAM_SEARCH : WHISPER_SAMPLING_GREEDY);
        p.n_threads = ear->threads;
        p.beam_search.beam_size = beams;
        p.no_context = true;
        p.print_special = p.print_progress = p.print_realtime = p.print_timestamps = false;
        p.token_timestamps = true;
        p.suppress_nst = true;
        p.initial_prompt = hint;
        p.language = tongue;
        p.abort_callback = [](void * w) { return static_cast<Watch *>(w)->stop(); };
        p.abort_callback_user_data = &watch;
        p.encoder_begin_callback = [](whisper_context *, whisper_state *, void * w) {
            static_cast<Watch *>(w)->writing = false;
            return !static_cast<Watch *>(w)->stop();
        };
        p.encoder_begin_callback_user_data = &watch;
        p.logits_filter_callback = [](whisper_context *, whisper_state *, const whisper_token_data *, int, float *, void * w) {
            static_cast<Watch *>(w)->writing = true;
            static_cast<Watch *>(w)->written++;
        };
        p.logits_filter_callback_user_data = &watch;

        const int r = whisper_full(ear->ctx, p, pcm, length);
        if (watch.stopped) {
            return 1;
        }
        if (r != 0) {
            return 2;
        }
        const whisper_token end = whisper_token_eot(ear->ctx);
        for (int s = 0; s < whisper_full_n_segments(ear->ctx); s++) {
            const float silent = whisper_full_get_segment_no_speech_prob(ear->ctx, s);
            for (int t = 0; t < whisper_full_n_tokens(ear->ctx, s); t++) {
                const whisper_token_data d = whisper_full_get_token_data(ear->ctx, s, t);
                if (d.id >= end) {
                    continue;
                }
                const char * text = whisper_token_to_str(ear->ctx, d.id);
                piece(who, s, silent, text, std::strlen(text), d.t0, d.t1, d.t_dtw, d.p);
            }
        }
        return 0;
    } catch (...) {
        return 2;
    }
}

} // extern "C"
