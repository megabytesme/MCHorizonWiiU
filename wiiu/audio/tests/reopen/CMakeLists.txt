# Configure with powerpc-eabi-cmake and build with the pinned Cafe toolchain.
cmake_minimum_required(VERSION 3.13)
project(horizon_cafe_ax_reopen C)

add_executable(horizon_cafe_ax_reopen main.c)
target_compile_options(horizon_cafe_ax_reopen PRIVATE -Wall -Wextra -Werror)
wut_create_rpx(horizon_cafe_ax_reopen)
