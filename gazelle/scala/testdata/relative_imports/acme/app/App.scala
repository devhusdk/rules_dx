package com.acme
package app

import collection.Seq
import util.Strings
import xml.Elem
import com.acme.model.Kinds
import Kinds._

class Report(names: Seq[String], source: Elem) {
  def text: String = Strings.trim(names.mkString) + first
}
