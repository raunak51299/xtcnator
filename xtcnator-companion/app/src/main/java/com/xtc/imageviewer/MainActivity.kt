package com.xtc.imageviewer

import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import com.xtc.imageviewer.ui.XtcApp
import com.xtc.imageviewer.ui.XtcTheme

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val intentUri: Uri? = intent?.data?.takeIf {
            it.scheme == "content" || it.scheme == "file"
        }
        setContent {
            XtcTheme {
                XtcApp(intentUri = intentUri)
            }
        }
    }
}
