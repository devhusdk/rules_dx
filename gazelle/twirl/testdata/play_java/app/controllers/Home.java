package controllers;

import play.mvc.Controller;
import play.mvc.Result;

public final class Home extends Controller {
  public Result index() {
    return ok(views.html.index.render("a"));
  }
}
