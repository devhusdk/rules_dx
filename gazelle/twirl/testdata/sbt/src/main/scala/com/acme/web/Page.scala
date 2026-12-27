package com.acme.web

import com.acme.html
import com.acme.model.Item

object Page {
  def render(items: Seq[Item]): String = html.index(items).body
}
