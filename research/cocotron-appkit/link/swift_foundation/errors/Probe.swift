// SPDX-License-Identifier: Apache-2.0
// This file deliberately imports only the test module, so Linux Foundation's
// own Error.localizedDescription extension cannot be selected.
import TirolErrors
func describe(_ error: any Error) -> String { error.localizedDescription }
