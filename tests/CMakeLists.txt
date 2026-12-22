# SPDX-License-Identifier: AGPL-3.0-or-later
# The plugin's suite: it sees only the built .clap, through the CLAP ABI (dlopen), and links no plugin code.
#   cargo build --release && cmake -S tests -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build && ctest --test-dir build
cmake_minimum_required(VERSION 3.20)
project(oscairn_sampler_tests LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 17)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
get_filename_component(REPO "${CMAKE_CURRENT_SOURCE_DIR}/.." ABSOLUTE)
# Where cargo put the plugin's library and pcbench: another profile, target or a release's folder.
set(CARGO_OUT "${REPO}/target/release" CACHE PATH "the folder of the built plugin library and pcbench")
set(CLAP "${CMAKE_BINARY_DIR}/oscairn-sampler.clap")
add_custom_target(plugin
    COMMAND ${CMAKE_COMMAND} -E copy_if_different "${CARGO_OUT}/${CMAKE_SHARED_LIBRARY_PREFIX}oscairn_sampler${CMAKE_SHARED_LIBRARY_SUFFIX}" "${CLAP}" VERBATIM)

# samplepack's C interface writes and reads the tests' packs.
list(APPEND CMAKE_MODULE_PATH "${REPO}/third_party/samplepack/cmake")
include(SamplePack)

add_executable(pcm_tests test_main.cpp alloc_guard.cpp test_notes.cpp test_budget.cpp test_state.cpp test_contexts.cpp
    test_alloc.cpp test_threads.cpp test_fuzz.cpp test_controls.cpp test_packs.cpp test_streaming.cpp test_waveforms.cpp
    test_sharing.cpp test_shared_samples.cpp test_sleep.cpp test_saved_states.cpp test_docs.cpp test_models.cpp)
target_include_directories(pcm_tests PRIVATE "${REPO}/third_party/clap/include" "${REPO}/third_party/oscairn-clap/include")
find_package(Threads REQUIRED)
target_link_libraries(pcm_tests PRIVATE samplepack::samplepack Threads::Threads ${CMAKE_DL_LIBS})
if(APPLE)
    # Counts allocations in every image of the process, the plugin's included (alloc_guard.cpp).
    add_library(pcm_alloc_interpose SHARED alloc_interpose.c)
    target_link_libraries(pcm_tests PRIVATE pcm_alloc_interpose)
endif()
# The samplepack tool makes the tests' packs from generated tones.
set(SAMPLEPACK_CLI "${CMAKE_BINARY_DIR}/samplepack-cli/release/samplepack")
add_custom_target(samplepack_cli ${SAMPLEPACK_CARGO} build --release --locked --offline -p samplepack-cli --target-dir "${CMAKE_BINARY_DIR}/samplepack-cli"
    WORKING_DIRECTORY "${REPO}/third_party/samplepack" BYPRODUCTS "${SAMPLEPACK_CLI}" COMMENT "cargo build samplepack (the tool)" VERBATIM)
add_dependencies(samplepack_cli samplepack_build)  # one cargo at a time: a first run installs the pinned toolchain
add_dependencies(pcm_tests samplepack_cli plugin)
target_compile_definitions(pcm_tests PRIVATE "SAMPLEPACK_CLI=\"${SAMPLEPACK_CLI}\""
    "PCM_SOURCE_DIR=\"${REPO}\""  # reads docs/ and the plugin's sources, runs tools/release/init_library.py
    "PCBENCH=\"${CARGO_OUT}/pcbench\"")  # its render and coverage

enable_testing()
add_test(NAME abi COMMAND pcm_tests "${CLAP}")
# The exported symbol list is exactly clap_entry.
add_test(NAME exports COMMAND python3 "${REPO}/tools/check_exports.py" "${CLAP}")
