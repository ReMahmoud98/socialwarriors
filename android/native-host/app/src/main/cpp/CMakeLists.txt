cmake_minimum_required(VERSION 3.22.1)
project(social_wars_android LANGUAGES C CXX)

add_library(social_wars_native_engine SHARED IMPORTED)
set_target_properties(social_wars_native_engine PROPERTIES
    IMPORTED_LOCATION "${CMAKE_CURRENT_SOURCE_DIR}/../jniLibs/${ANDROID_ABI}/libsocial_wars_native_engine.so"
)

add_library(social_wars_android SHARED native_bridge.cpp)
target_include_directories(social_wars_android PRIVATE
    "${CMAKE_CURRENT_SOURCE_DIR}/../../../../../native-engine/include"
)
target_compile_features(social_wars_android PRIVATE cxx_std_17)
target_compile_options(social_wars_android PRIVATE -Wall -Wextra)
target_link_libraries(social_wars_android
    social_wars_native_engine
    GLESv2
    android
    log
)
