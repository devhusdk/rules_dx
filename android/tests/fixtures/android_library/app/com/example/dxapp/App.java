package com.example.dxapp;

import android.app.Activity;
import android.os.Bundle;
import com.example.dxjava.Screen;

/** App fixture. */
public final class App extends Activity {
  @Override
  protected void onCreate(Bundle savedInstanceState) {
    super.onCreate(savedInstanceState);
    setTitle(R.string.app_name);
    getIntent().putExtras(Screen.state());
  }
}
