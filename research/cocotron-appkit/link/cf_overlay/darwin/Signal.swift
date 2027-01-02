// SPDX-License-Identifier: Apache-2.0
import SignalABI

// A disposition token, never a callable handler.
public var SIG_IGN: @convention(c) (Int32) -> Void { tirolIgnoredSignal() }
