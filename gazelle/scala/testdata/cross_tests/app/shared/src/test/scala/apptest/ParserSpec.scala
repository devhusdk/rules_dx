package apptest

import app.Parser
import org.scalatest.funsuite.AnyFunSuite

case class Config(line: String)

class ParserSpec extends AnyFunSuite {
  test("parser") {
    assert(Parser.parser == Parser && Config(SpecUtil.newline).line == "\n")
  }
}
