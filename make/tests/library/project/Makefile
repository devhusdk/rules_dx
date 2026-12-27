PREFIX ?= /usr/local

.PHONY: all clean install test

all: libgreet.a

libgreet.a: greet.o
	$(AR) $(ARFLAGS) $@ $^

greet.o: greet.c include/make_greet.h
	$(CC) $(CPPFLAGS) $(CFLAGS) -I include -c -o $@ greet.c

install: libgreet.a
	mkdir -p $(PREFIX)/lib $(PREFIX)/include
	cp libgreet.a $(PREFIX)/lib/
	cp include/make_greet.h $(PREFIX)/include/

test:

clean:
	rm -f greet.o libgreet.a
