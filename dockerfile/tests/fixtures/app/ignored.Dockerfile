FROM busybox:1.36@sha256:73aaf090f3d85aa34ee199857f03fa3a95c8ede2ffd4cc2cdb5b94e566b11662
# hadolint ignore=DL4006 # the pipe is intentional
RUN echo $HOME | wc -c
