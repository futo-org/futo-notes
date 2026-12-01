import Foundation

/// Turns a rejected hosted step into the sentence a person reads.
///
/// Rust answers with a variant, not a sentence, precisely so each one can be a
/// different thing to do about it — so this is a total switch over those
/// variants and never a stringified error. Two of them matter more than the
/// rest: `SignInAgain` must read as "sign in again" and never as a broken or
/// reset vault, and `RecoveryKeyTypo` must name the typo rather than claim the
/// key is wrong (parent spec user stories 18 and 22).
///
/// A hand-written mirror of `src/features/sync/hostedSyncErrors.ts`,
/// registered in `scripts/drift-registry.json`.
func hostedErrorMessage(_ error: Error) -> LocalizedMessage {
    guard let hosted = error as? HostedError else {
        return LocalizedMessage("sync.hosted.errors.unexpected")
    }
    switch hosted {
    case .SignInAgain:
        return LocalizedMessage("sync.hosted.errors.signInAgain")
    case .NotSignedIn:
        return LocalizedMessage("sync.hosted.errors.notSignedIn")
    case .NotHosted:
        return LocalizedMessage("sync.hosted.errors.notHosted")
    case .SignInMismatch:
        return LocalizedMessage("sync.hosted.errors.signInMismatch")
    case .SignInRefused:
        return LocalizedMessage("sync.hosted.errors.signInRefused")
    case .SignUpNotAllowed:
        return LocalizedMessage("sync.hosted.errors.signUpNotAllowed")
    case .SignInExpired:
        return LocalizedMessage("sync.hosted.errors.signInExpired")
    case .SignInAccountChanged:
        return LocalizedMessage("sync.hosted.errors.signInAccountChanged")
    case .ReauthenticationRequired:
        return LocalizedMessage("sync.hosted.errors.reauthenticationRequired")
    case .NoRegion:
        return LocalizedMessage("sync.hosted.errors.noRegion")
    case .PurgeStarted:
        return LocalizedMessage("sync.hosted.errors.purgeStarted")
    case .SessionNotFound:
        return LocalizedMessage("sync.hosted.errors.sessionNotFound")
    case .AlreadySubscribed:
        return LocalizedMessage("sync.hosted.errors.alreadySubscribed")
    case .ManagedByStore:
        return LocalizedMessage("sync.hosted.errors.managedByStore")
    case .BillingUnavailable:
        return LocalizedMessage("sync.hosted.errors.billingUnavailable")
    case .StoreSubscriptionOwnedElsewhere:
        return LocalizedMessage("sync.hosted.errors.storeSubscriptionOwnedElsewhere")
    case .InvalidPurchase:
        return LocalizedMessage("sync.hosted.errors.invalidPurchase")
    case .AccountPendingDeletion:
        return LocalizedMessage("sync.hosted.errors.accountPendingDeletion")
    case .Server:
        return LocalizedMessage("sync.hosted.errors.server")
    case .Network:
        return LocalizedMessage("sync.hosted.errors.network")
    case .NotEntitled:
        return LocalizedMessage("sync.hosted.errors.notEntitled")
    case .VaultAlreadyExists:
        return LocalizedMessage("sync.hosted.errors.vaultAlreadyExists")
    case .NoVault:
        return LocalizedMessage("sync.hosted.errors.noVault")
    case .VaultPasswordTooShort(let minimum):
        return LocalizedMessage(
            "sync.hosted.errors.vaultPasswordTooShort",
            arguments: ["minimum": minimum]
        )
    case .WrongVaultPassword:
        return LocalizedMessage("sync.hosted.errors.wrongVaultPassword")
    case .RecoveryKeyFormat:
        return LocalizedMessage("sync.hosted.errors.recoveryKeyFormat")
    case .RecoveryKeyTypo:
        return LocalizedMessage("sync.hosted.errors.recoveryKeyTypo")
    case .WrongRecoveryKey:
        return LocalizedMessage("sync.hosted.errors.wrongRecoveryKey")
    case .NoRecoveryKey:
        return LocalizedMessage("sync.hosted.errors.noRecoveryKey")
    case .VaultKeyChangedElsewhere:
        return LocalizedMessage("sync.hosted.errors.vaultKeyChangedElsewhere")
    case .SecretStore:
        return LocalizedMessage("sync.hosted.errors.secretStore")
    case .Crypto:
        return LocalizedMessage("sync.hosted.errors.crypto")
    case .PairingCodeInvalid:
        return LocalizedMessage("sync.hosted.errors.pairingCodeInvalid")
    case .PairingRefused:
        return LocalizedMessage("sync.hosted.errors.pairingRefused")
    case .PairingAlreadyKeyed:
        return LocalizedMessage("sync.hosted.errors.pairingAlreadyKeyed")
    case .PairingExpired:
        return LocalizedMessage("sync.hosted.errors.pairingExpired")
    case .PairingNotStarted:
        return LocalizedMessage("sync.hosted.errors.pairingNotStarted")
    case .VaultLocked:
        return LocalizedMessage("sync.hosted.errors.vaultLocked")
    }
}
