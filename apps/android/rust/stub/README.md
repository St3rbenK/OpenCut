`libggml-blas.a` is an empty archive. whisper-rs-sys 0.15 decides to link
`ggml-blas` by checking whether the *build machine* is a Mac
(`cfg!(target_os = "macos")` in its build script), so building for Android
on a Mac asks for a library that isn't built (BLAS is off for Android).
Nothing references it; `build-android.sh` adds this folder to the link path.
