package view

import com.acme.model.Model
import com.acme.shared.Reader
import com.acme.shared.Writer

class View(val model: Model, val reader: Reader, val writer: Writer)
