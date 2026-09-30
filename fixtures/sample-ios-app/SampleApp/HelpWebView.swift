//
//  HelpWebView.swift
//  SampleApp
//
//  Created by Crampet contributors.
//

import SwiftUI
import WebKit

/// A WKWebView with local HTML (no network), to check the driver copes with web content.
struct HelpWebView: UIViewRepresentable {
  private static let html = """
    <!doctype html>
    <html>
    <head>
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <style>body { font-family: -apple-system; padding: 16px; }</style>
    </head>
    <body>
    <h1 id="heading">Help Center</h1>
    <p>Find answers to common questions about payments, cards and your account.</p>
    <button onclick="document.getElementById('heading').textContent = 'Thanks'">Contact us</button>
    </body>
    </html>
    """

  func makeUIView(context: Context) -> WKWebView {
    let webView = WKWebView()
    webView.loadHTMLString(Self.html, baseURL: nil)
    return webView
  }

  func updateUIView(_ webView: WKWebView, context: Context) {}
}
