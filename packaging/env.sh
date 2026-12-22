# Sourced by what builds a release. The speech engine otherwise uses whatever
# the processor it is built on can do, and would crash on one that can't. This
# is x86-64-v3: Intel's Haswell, AMD's Zen, and everything since.
export TRANSCRIBE_CMAKE_ARGS="-DTRANSCRIBE_X86_CONSERVATIVE=ON -DGGML_SSE42=ON -DGGML_AVX=ON -DGGML_AVX2=ON -DGGML_FMA=ON -DGGML_F16C=ON -DGGML_BMI2=ON"
# Veron draws its interface for the web client while it is built. The processor
# does that, as there may be no graphics card, and there is no session either.
export VK_LOADER_DRIVERS_SELECT='lvp*'
export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-$(mktemp -d)}
