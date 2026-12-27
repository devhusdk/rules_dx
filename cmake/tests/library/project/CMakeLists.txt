cmake_minimum_required(VERSION 3.28)
project(greet LANGUAGES C)

add_library(greet greet.c)
target_include_directories(greet PRIVATE include)
set_target_properties(greet PROPERTIES WINDOWS_EXPORT_ALL_SYMBOLS ON)

install(TARGETS greet)
install(FILES include/cmake_greet.h TYPE INCLUDE)
