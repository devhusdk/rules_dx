package controllers

import models.User
import play.api.mvc.BaseController

abstract class Users extends BaseController {
  def list = Action { Ok(views.html.users.list(Seq(User("a")))) }
}
