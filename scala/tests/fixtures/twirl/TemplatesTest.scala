import models.Person
import org.scalatest.funsuite.AnyFunSuite

final class TemplatesTest extends AnyFunSuite {
  private val ada: Person = Person(name = "<Ada>")

  test("a template calls another one and escapes text") {
    val page: String = views.html.users.list(Seq(ada)).body
    assert(
      page.contains("<title>Users</title>") && page.contains(
        "<li>&lt;Ada&gt;</li>"
      )
    )
  }

  test("a folder outside views puts the format before the name") {
    assert(mail.txt.hello(ada).body.trim === "Hello <Ada>!")
  }
}
