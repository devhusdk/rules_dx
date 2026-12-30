cmake_minimum_required(VERSION 3.20)
project(cmake_probe C)

find_package(Ruby REQUIRED)
execute_process(
    COMMAND "${Ruby_EXECUTABLE}" -rrbconfig -e "print RbConfig::CONFIG['DLEXT']"
    OUTPUT_VARIABLE RUBY_DLEXT
    COMMAND_ERROR_IS_FATAL ANY
)

add_library(cmake_probe MODULE cmake_probe.c)
target_include_directories(cmake_probe SYSTEM PRIVATE ${Ruby_INCLUDE_DIRS})
set_target_properties(cmake_probe PROPERTIES PREFIX "" SUFFIX ".${RUBY_DLEXT}")
if(APPLE)
    target_link_options(cmake_probe PRIVATE -undefined dynamic_lookup)
elseif(WIN32)
    target_link_libraries(cmake_probe PRIVATE ${Ruby_LIBRARIES})
endif()

install(TARGETS cmake_probe LIBRARY DESTINATION cmake_probe)
