// 1. create a local share
// 2. send a NewShare Object to the consumer
// 3. Receive response

use ocm_types::discovery::Discovery;

enum SendShareStates {
    FoundRecipient{recipient: String, recieving_server: Discovery},
    NewShare{share_info: String},
    CreatedShare{share_info: String},
    AcceptedShare,
    ExpiredShare,
    DeletedShare,
}
