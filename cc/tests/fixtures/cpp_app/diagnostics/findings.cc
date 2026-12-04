extern "C" int atoi(const char *text);

int Scaled(int value) { return value * 42; }

int Parse(const char *text) { return atoi(text); }
