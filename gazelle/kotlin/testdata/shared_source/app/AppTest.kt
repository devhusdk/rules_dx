package app

import hello.Hello

class AppTest {
  @Test
  fun runs() {
    assert(App().run() == Hello.greet())
  }
}
