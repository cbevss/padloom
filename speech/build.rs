//! Compiles whisper.cpp (`vendor/whisper.cpp`) and the few calls Padloom makes to it (`ear.cpp`).

use std::path::{Path, PathBuf};

fn main() {
    let here = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR"));
    let whisper = here.join("../vendor/whisper.cpp");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=ear.cpp");
    println!("cargo:rerun-if-changed={}", whisper.display());

    let ggml = whisper.join("ggml/src");
    let cpu = ggml.join("ggml-cpu");
    let all = |dir: &Path, names: &[&str]| names.iter().map(|n| dir.join(n)).collect::<Vec<_>>();

    // Only what does the sums is made for newer processors. The rest also runs, or is started, on
    // one that is too old, which `Ear::open` then turns down.
    let sums_c = all(&cpu, &["ggml-cpu.c", "quants.c", "arch/x86/quants.c"]);
    let sums_cpp = all(&cpu, &["ops.cpp", "vec.cpp", "binary-ops.cpp", "unary-ops.cpp", "repack.cpp", "arch/x86/repack.cpp", "llamafile/sgemm.cpp"]);
    let c = all(&ggml, &["ggml.c", "ggml-alloc.c", "ggml-quants.c"]);
    let mut cpp = all(&ggml, &["ggml.cpp", "ggml-backend.cpp", "ggml-backend-reg.cpp", "ggml-threading.cpp", "gguf.cpp", "ggml-cpu/ggml-cpu.cpp", "ggml-cpu/traits.cpp", "ggml-cpu/hbm.cpp", "ggml-cpu/amx/amx.cpp", "ggml-cpu/amx/mmq.cpp"]);
    cpp.push(whisper.join("src/whisper.cpp"));
    cpp.push(here.join("ear.cpp"));

    for (name, files, plus, newer) in [("ear_sums_c", sums_c, false, true), ("ear_sums", sums_cpp, true, true), ("ear_c", c, false, false), ("ear", cpp, true, false)] {
        let mut b = cc::Build::new();
        b.cpp(plus).files(files);
        for dir in ["include", "src", "ggml/include", "ggml/src", "ggml/src/ggml-cpu"] {
            b.include(whisper.join(dir));
        }
        for (key, value) in [("NDEBUG", None), ("_CRT_SECURE_NO_WARNINGS", None), ("_WIN32_WINNT", Some("0x0A00")), ("GGML_USE_CPU", None), ("GGML_USE_CPU_REPACK", None), ("GGML_USE_LLAMAFILE", None), ("GGML_SCHED_MAX_COPIES", Some("4")), ("GGML_VERSION", Some("\"0.9.5\"")), ("GGML_COMMIT", Some("\"\"")), ("WHISPER_VERSION", Some("\"1.8.3\""))] {
            b.define(key, value);
        }
        // Without this it takes minutes for a clip, so the app being built for a try has it too.
        b.opt_level(3).debug(false).warnings(false);
        if b.get_compiler().is_like_msvc() {
            b.flag("/utf-8").flag("/bigobj").flag(if plus { "/std:c++17" } else { "/std:c11" });
            if plus {
                b.flag("/EHsc");
            }
            // Without "inline", small shared functions made for newer processors could end up being
            // used by everything else in Padloom.
            if newer {
                b.flag("/arch:AVX2").flag("/Zc:inline");
            }
        } else {
            b.std(if plus { "c++17" } else { "c11" });
            if newer {
                b.flag("-mavx2").flag("-mfma").flag("-mf16c");
            }
        }
        b.compile(name);
    }
    println!("cargo:rustc-link-lib=dylib=advapi32");
}
