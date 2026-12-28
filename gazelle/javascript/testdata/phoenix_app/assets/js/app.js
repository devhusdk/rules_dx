import "phoenix_html";
import { Socket } from "phoenix";
import { hooks } from "phoenix-colocated/shop";
import { LiveSocket } from "phoenix_live_view";
import topbar from "../vendor/topbar";

topbar.show();
new LiveSocket("/live", Socket, { hooks }).connect();
