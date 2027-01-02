// SPDX-License-Identifier: Apache-2.0
import class Foundation.Bundle
@_spi(Tirol) import SwiftUI

let bundle = Bundle(path: CommandLine.arguments[1])!
var env = EnvironmentValues()
precondition(env.truncationMode == .tail)
env.font = .headline
env.foregroundColor = .blue
env.truncationMode = .middle
let first = Text("window", bundle: bundle).font(.title).bold().foregroundColor(.red)
let key: LocalizedStringKey = "row \(-4, specifier: "%d"), col \(UInt(7), specifier: "%u")"
let second = Text(key, tableName: "Terminal", bundle: bundle).monospacedDigit()
let joined = first + second
let runs = joined.runs(in: env)!
precondition(runs.count == 2 && runs[0].string == "Fenêtre" && runs[1].string == "列 7 · ligne -4")
precondition(runs[0].font == .title.bold() && runs[0].foreground == .red && !runs[0].tabularDigits)
precondition(runs[1].font == .headline && runs[1].foreground == .blue && runs[1].tabularDigits)
let styled = joined.fontWeight(.medium).foregroundColor(nil).runs(in: env)!
precondition(styled[0].font == .title.weight(.medium) && styled[0].foreground == .blue)
precondition(styled[1].font == .headline.weight(.medium))
precondition(first.font(nil).fontWeight(nil).runs(in: env)![0].font == .headline)
precondition(first.runs(in: env)![0].font == .title.bold())
let snapshot = env
env.truncationMode = .head
precondition(env.truncationMode == .head && snapshot.truncationMode == .middle)
precondition(Text("window", tableName: "Terminal", bundle: bundle).runs(in: env)![0].string == "Terminal")
precondition(Text("missing", bundle: bundle).runs(in: env)![0].string == "missing")
precondition(Text("empty", bundle: bundle).runs(in: env)![0].string.isEmpty)
let raw = "window!".dropLast()
precondition(Text(raw).runs(in: env)![0].string == "window")
let bad: LocalizedStringKey = "bad \(1, specifier: "%d")"
precondition((first + Text(bad, tableName: "Terminal", bundle: bundle)).runs(in: env) == nil)

precondition(MemoryLayout<Text>.size == 32)
func tag(_ text: Text) -> UInt8 { withUnsafeBytes(of: text) { $0[16] } }
precondition(tag(Text(raw)) == 0 && tag(first) == 1 && tag(joined) == 1)
print("PASS Bundle tables, typed translation, styled runs, storage tags and truncation environment")
