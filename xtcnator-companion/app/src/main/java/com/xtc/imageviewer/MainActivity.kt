package com.xtc.imageviewer

import android.net.Uri
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.viewModels
import com.xtc.imageviewer.ui.XtcApp
import com.xtc.imageviewer.ui.XtcTheme
import com.xtc.imageviewer.ui.XtcViewModel

class MainActivity : ComponentActivity() {
    private val viewModel: XtcViewModel by viewModels()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val intentUri: Uri? = intent?.data?.takeIf {
            it.scheme == "content" || it.scheme == "file"
        }
        if (intentUri != null) viewModel.openExternal(intentUri)
        setContent {
            XtcTheme {
                XtcApp(viewModel)
            }
        }
    }
}
