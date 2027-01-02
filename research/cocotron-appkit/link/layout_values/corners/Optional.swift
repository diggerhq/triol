// SPDX-License-Identifier: Apache-2.0
@frozen public enum Optional<Wrapped> {
  case none
  case some(Wrapped)
}
