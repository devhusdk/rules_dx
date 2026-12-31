import models.Person
import models.Site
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

  test("a template takes constructor, default and implicit parameters") {
    implicit val language: String = "en"
    val summary: views.html.summary = new views.html.summary(new Site)
    val page: String = summary("Users", Seq("ada")).body
    assert(
      page.contains("<h1 lang=\"en\">Users Example 2</h1>") && page
        .contains("<li class=\"row0\">ADA</li>")
    )
  }
}
